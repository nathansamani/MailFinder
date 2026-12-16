//! The hunt: search pages find websites, ten readers visit them and pick up addresses.
use crate::extract::{self, Page};
use crate::intent::{Intent, fold};
use crate::sources::{self, Place, RegisterCompany, Trade};
use regex::Regex;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};
use url::Url;

pub const THREADS: usize = 10;
pub const ATTEMPTS: usize = 3;
pub const PAGE_TIMEOUT_S: u64 = 20;
pub const TIMEOUTS_BEFORE_SKIP: usize = 3;
const MAX_PAGE_BYTES: u64 = 3 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize, Default)]
pub enum Mode {
    #[default]
    Fast,
    Detailed,
}

struct Limits {
    queries: usize,
    result_pages: usize,
    companies: usize,
    pages_per_site: usize,
    sites: usize,
    external_per_page: usize,
}

impl Mode {
    fn limits(self) -> Limits {
        match self {
            Mode::Fast => Limits { queries: 4, result_pages: 1, companies: 300, pages_per_site: 5, sites: 120, external_per_page: 5 },
            Mode::Detailed => Limits { queries: 10, result_pages: 3, companies: 2000, pages_per_site: 12, sites: 600, external_per_page: 25 },
        }
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Found {
    pub email: String,
    pub name: String,
    pub page: String,
    /// 3 = very relevant, 2 = relevant, 1 = to check
    pub rank: u8,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub socials: Vec<String>,
    #[serde(default)]
    pub siret: String,
    #[serde(default)]
    pub location: String,
}

impl Found {
    /// Absorbs higher-confidence rank and missing enrichment fields from another sighting.
    pub fn merge_from(&mut self, other: Found) {
        if other.rank > self.rank {
            self.rank = other.rank;
            if !other.name.is_empty() {
                self.name = other.name;
            }
            if !other.page.is_empty() {
                self.page = other.page;
            }
        }
        if self.phone.is_empty() && !other.phone.is_empty() {
            self.phone = other.phone;
        }
        if self.siret.is_empty() && !other.siret.is_empty() {
            self.siret = other.siret;
        }
        if self.location.is_empty() && !other.location.is_empty() {
            self.location = other.location;
        }
        for s in other.socials {
            if !self.socials.contains(&s) {
                self.socials.push(s);
            }
        }
    }
}

pub enum Event {
    Step(String),
    /// One more address to look at.
    Queued,
    /// One looked at; true when a website was really read.
    Checked(bool),
    Mail(Found),
    Problem(String),
    Done,
}

/// Places where company addresses aren't published, or that only host other people's pages.
const SKIP_HOSTS: &[&str] = &[
    "google.", "bing.com", "yahoo.", "duckduckgo.com", "brave.com", "yandex.", "baidu.com", "ask.com", "msn.com",
    "microsoft.com", "apple.com", "facebook.com", "instagram.com", "linkedin.com", "twitter.com", "x.com", "t.co",
    "tiktok.com", "youtube.com", "youtu.be", "pinterest.", "snapchat.com", "whatsapp.com", "wa.me", "t.me", "reddit.com",
    "wikipedia.org", "wikimedia.org", "wiktionary.org", "wikidata.org", "amazon.", "leboncoin.fr", "indeed.", "glassdoor.",
    "tripadvisor.", "w3.org", "schema.org", "gstatic.com", "googleapis.com", "doubleclick", "cloudflare.com", "imdb.com",
    "spotify.com", "vimeo.com", "dailymotion.com", "cnil.fr", "ovh.", "ovhcloud.com", "wordpress.org", "wordpress.com",
    "wix.com", "jimdo.com", "legifrance.gouv.fr", "hackerone.com", "mozilla.org", "adobe.com", "github.com",
    "waze.com", "openstreetmap.org", "paypal.com", "stripe.com", "calendly.com", "linktr.ee", "eventbrite.",
    "reverso.net", "larousse.fr", "linguee.", "dictionary.", "cambridge.org", "thefreedictionary.com",
];
const SKIP_FILES: &[&str] = &[
    "3gp", "7z", "avi", "bin", "bmp", "css", "csv", "dmg", "doc", "docx", "exe", "flv", "gif", "gz", "ico", "ics", "jar",
    "jpeg", "jpg", "js", "json", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "mpg", "ogg", "pdf", "png", "ppt", "pptx",
    "rar", "rss", "svg", "swf", "tar", "tif", "tiff", "wav", "webm", "webp", "wmv", "woff", "xls", "xlsx", "xml", "zip",
];
/// Pages where companies publish their address, best first.
const CONTACT_WORDS: &[&str] = &[
    "contact", "mentions", "legal", "impressum", "a-propos", "a propos", "apropos", "about", "qui-sommes", "qui sommes",
    "equipe", "team", "agence", "cgv", "confidentialite", "privacy", "infos", "coordonnees", "devis", "booking",
];
const FREE_MAIL: &[&str] = &[
    "gmail.com", "hotmail.", "outlook.", "live.", "yahoo.", "orange.fr", "wanadoo.fr", "free.fr", "sfr.fr", "laposte.net",
    "icloud.com", "me.com", "neuf.fr", "bbox.fr", "protonmail.com", "proton.me", "msn.com", "aol.com", "gmx.", "club-internet.fr",
];
/// How the app introduces itself to the open data services.
const APP_NAME: &str = "MailFinder/1.1";
const USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn host_of(u: &Url) -> String {
    u.host_str().unwrap_or("").trim_start_matches("www.").to_lowercase()
}

fn host_matches(host: &str, pattern: &str) -> bool {
    if let Some(stem) = pattern.strip_suffix('.') {
        host.split('.').any(|l| l == stem)
    } else {
        host == pattern || host.ends_with(&format!(".{pattern}"))
    }
}

fn visitable(u: &Url) -> bool {
    // Public named sites only: never the local network.
    let Some(url::Host::Domain(h)) = u.host() else { return false };
    if !matches!(u.scheme(), "http" | "https") || !h.contains('.') || h.ends_with(".local") || h.ends_with(".localhost") {
        return false;
    }
    let last = u.path().rsplit('/').next().unwrap_or("");
    let ext = last.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    !SKIP_FILES.contains(&ext.as_str())
}

fn skipped_host(host: &str) -> bool {
    SKIP_HOSTS.iter().any(|p| host_matches(host, p))
}

// ---------------------------------------------------------------- web search page

/// At least this long between two requests to the search page.
const SEARCH_PAUSE_MS: u64 = 6000;

fn search_address(query: &str, page: usize) -> Url {
    let start = if page == 0 { 0 } else { 10 + (page - 1) * 15 };
    Url::parse_with_params("https://html.duckduckgo.com/html/", [("q", query), ("kl", "fr-fr"), ("s", &start.to_string())])
        .expect("fixed address")
}

/// Real address behind a result link.
fn unwrap_result(u: &Url) -> Option<Url> {
    let real = if host_of(u) == "duckduckgo.com" && u.path() == "/l/" {
        Url::parse(&u.query_pairs().find(|(n, _)| n == "uddg")?.1).ok()?
    } else {
        return None;
    };
    (visitable(&real) && !skipped_host(&host_of(&real))).then_some(real)
}

// ---------------------------------------------------------------- shared state

#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    /// Result of the web search, or the site the person typed.
    Search,
    /// Link on a result page.
    Link,
    /// Business listed on the map with its website.
    Map,
    /// Guessed from a company name in the official register.
    Register,
}

#[derive(Clone, Default)]
struct SiteMeta {
    phone: String,
    socials: BTreeSet<String>,
    siret: String,
    location: String,
}

enum Job {
    Site(Url, From, SiteMeta),
    Company(RegisterCompany),
}

#[derive(Default)]
struct Queue {
    results: VecDeque<Job>,
    others: VecDeque<Job>,
    active: usize,
    sites: usize,
    searching: bool,
    seen_urls: HashSet<String>,
    per_host: HashMap<String, usize>,
}

struct Hunt {
    agent: ureq::Agent,
    intent: Option<Intent>,
    limits: Limits,
    prefix: String,
    queue: Mutex<Queue>,
    wake: Condvar,
    stop: Arc<AtomicBool>,
    found_source: AtomicBool,
    /// Words of the request that name the place, once known.
    place_words: std::sync::OnceLock<Vec<String>>,
    tx: Sender<Event>,
    notify: Arc<dyn Fn() + Send + Sync>,
}

enum Fetch {
    Page(String, Url),
    Timeout,
    Nothing,
}

pub fn start(text: String, mode: Mode, stop: Arc<AtomicBool>, tx: Sender<Event>, notify: impl Fn() + Send + Sync + 'static) {
    let items = crate::intent::split_batch(&text);
    let queries = if items.is_empty() { vec![text] } else { items };
    start_batch(queries, mode, stop, tx, notify);
}

pub fn start_batch(
    queries: Vec<String>,
    mode: Mode,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    notify: impl Fn() + Send + Sync + 'static,
) {
    let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(notify);
    std::thread::spawn(move || {
        let total = queries.len();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(PAGE_TIMEOUT_S)))
            .timeout_connect(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .max_redirects(6)
            .user_agent(USER_AGENT)
            .build()
            .into();

        for (idx, text) in queries.into_iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let prefix = if total > 1 {
                format!("Lot {}/{total} ({text}) · ", idx + 1)
            } else {
                String::new()
            };
            let site = crate::intent::as_site(&text);
            let mut limits = mode.limits();
            if site.is_some() {
                // One site asked for: read it in depth.
                limits.pages_per_site = if mode == Mode::Fast { 40 } else { 200 };
                limits.external_per_page = 0;
            }
            let hunt = Arc::new(Hunt {
                agent: agent.clone(),
                intent: site.is_none().then(|| Intent::parse(&text)),
                limits,
                prefix,
                queue: Mutex::new(Queue { searching: true, ..Default::default() }),
                wake: Condvar::new(),
                stop: stop.clone(),
                found_source: AtomicBool::new(false),
                place_words: Default::default(),
                tx: tx.clone(),
                notify: notify.clone(),
            });
            let workers: Vec<_> = (0..THREADS)
                .map(|_| {
                    let h = hunt.clone();
                    std::thread::spawn(move || h.work())
                })
                .collect();
            match site {
                Some(u) => {
                    hunt.step(format!("Lecture du site {}", host_of(&u)));
                    hunt.push(u, From::Search, SiteMeta::default());
                }
                None => hunt.search(),
            }
            hunt.queue.lock().unwrap().searching = false;
            hunt.wake.notify_all();
            for w in workers {
                let _ = w.join();
            }
        }
        let _ = tx.send(Event::Done);
        (notify)();
    });
}

impl Hunt {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        (self.notify)();
    }

    fn step(&self, msg: impl Into<String>) {
        let s = msg.into();
        self.send(Event::Step(format!("{}{s}", self.prefix)));
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn rest(&self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end && !self.stopped() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn push(&self, url: Url, from: From, meta: SiteMeta) -> bool {
        let host = host_of(&url);
        let mut q = self.queue.lock().unwrap();
        if q.sites >= self.limits.sites || !q.seen_urls.insert(url.as_str().trim_end_matches('/').to_string()) {
            return false;
        }
        let visits = q.per_host.entry(host).or_insert(0);
        // Several results may come from one directory; anything else gets a single visit.
        if *visits >= if from == From::Search { 4 } else { 1 } {
            return false;
        }
        *visits += 1;
        q.sites += 1;
        if matches!(from, From::Search | From::Map) {
            q.results.push_back(Job::Site(url, from, meta));
        } else {
            q.others.push_back(Job::Site(url, from, meta));
        }
        drop(q);
        self.wake.notify_one();
        self.send(Event::Queued);
        true
    }

    // ------------------------------------------------------------ finding sites

    fn search(&self) {
        let intent = self.intent.as_ref().expect("keyword search");
        let trade = sources::trade(&intent.words);
        self.step("Lecture de votre demande");
        let place = self.locate(intent);
        let _ = self.place_words.set(place.as_ref().map(|p| p.words.clone()).unwrap_or_default());
        std::thread::scope(|s| {
            s.spawn(|| self.web_search(intent));
            if let (Some(t), Some(p)) = (&trade, &place) {
                s.spawn(|| self.map(t, p));
            }
            self.register(intent, trade.as_ref(), place.as_ref());
        });
        if self.queue.lock().unwrap().per_host.is_empty() && !self.found_source.load(Ordering::Relaxed) && !self.stopped() {
            self.send(Event::Problem("Aucune source ne répond. Vérifiez votre connexion à Internet, puis réessayez.".into()));
        }
        self.step("Lecture des sites trouvés");
    }

    fn json(&self, address: &str) -> Option<serde_json::Value> {
        for attempt in 0..ATTEMPTS {
            if self.stopped() {
                return None;
            }
            if let Ok(mut r) = self.agent.get(address).header("User-Agent", APP_NAME).call() {
                if r.status().as_u16() == 200 {
                    self.found_source.store(true, Ordering::Relaxed);
                    let text = r.body_mut().with_config().limit(20 * 1024 * 1024).read_to_string().ok()?;
                    return serde_json::from_str(&text).ok();
                }
            }
            self.rest(1200 * (attempt as u64 + 1));
        }
        None
    }

    fn locate(&self, intent: &Intent) -> Option<Place> {
        for guess in sources::place_guesses(&intent.words) {
            for (level, address) in sources::place_addresses(&guess) {
                if let Some(p) = self.json(&address).and_then(|v| sources::read_place(&guess, level, &v)) {
                    return Some(p);
                }
                if self.stopped() {
                    return None;
                }
            }
        }
        None
    }

    /// Companies of that trade in that place, from the State's open register.
    fn register(&self, intent: &Intent, trade: Option<&Trade>, place: Option<&Place>) {
        let place_words: &[String] = place.map_or(&[], |p| &p.words);
        let subject: Vec<&str> = intent.words.iter().filter(|w| !place_words.contains(w)).map(String::as_str).collect();
        let by_name = subject.join(" ");
        // With a known trade: its activity codes. Otherwise: companies whose name says it.
        let (codes, words): (&[&str], Option<&str>) = match trade {
            Some(t) => (t.codes, None),
            None if by_name.len() >= 3 => (&[], Some(&by_name)),
            None => return,
        };
        let area = place.map_or("en France".to_string(), |p| format!("à {}", p.name));
        let mut seen = HashSet::new();
        let mut page = 1;
        loop {
            self.step(format!("Registre des entreprises {area} : {} sociétés", seen.len()));
            let Some(v) = self.json(&sources::register_address(codes, words, place, page)) else { break };
            let (companies, pages) = sources::read_register(&v);
            for c in companies {
                if seen.len() < self.limits.companies && seen.insert(c.name.clone()) {
                    self.queue.lock().unwrap().others.push_back(Job::Company(c));
                    self.wake.notify_one();
                    self.send(Event::Queued);
                }
            }
            page += 1;
            if page > pages || seen.len() >= self.limits.companies || self.stopped() {
                break;
            }
            self.rest(250);
        }
    }

    fn map(&self, trade: &Trade, place: &Place) {
        let Some(query) = sources::map_query(trade, place) else { return };
        let address = Url::parse_with_params("https://overpass-api.de/api/interpreter", [("data", query)]).expect("fixed address");
        let Some(v) = self.json(address.as_str()) else { return };
        for b in sources::read_map(&v) {
            let meta = SiteMeta {
                phone: b.phone.clone().unwrap_or_default(),
                socials: BTreeSet::new(),
                siret: b.siret.clone().unwrap_or_default(),
                location: b.location.clone().unwrap_or_default(),
            };
            if let Some(m) = b.email.as_deref().and_then(extract::clean) {
                let page = b.website.clone().unwrap_or_else(|| "https://www.openstreetmap.org".into());
                self.send(Event::Mail(Found {
                    email: m,
                    name: b.name.clone(),
                    page,
                    rank: 3,
                    phone: meta.phone.clone(),
                    socials: Vec::new(),
                    siret: meta.siret.clone(),
                    location: meta.location.clone(),
                }));
            }
            if let Some(u) = b.website.and_then(|w| Url::parse(&w).ok()).filter(|u| visitable(u) && !skipped_host(&host_of(u))) {
                self.push(u, From::Map, meta);
            }
        }
    }

    fn web_search(&self, intent: &Intent) {
        for page in 0..self.limits.result_pages {
            for query in intent.variants.iter().take(self.limits.queries) {
                let Fetch::Page(html, base) = self.fetch(&search_address(query, page), 1) else {
                    // The search page asks for a break: respect it, the other sources carry on.
                    return;
                };
                self.found_source.store(true, Ordering::Relaxed);
                let mut seen = HashSet::new();
                for u in extract::read_page(&html, &base).links.into_iter().filter_map(|(u, _)| unwrap_result(&u)) {
                    if seen.insert(u.to_string()) {
                        self.push(u, From::Search, SiteMeta::default());
                    }
                }
                self.rest(SEARCH_PAUSE_MS);
                if self.stopped() {
                    return;
                }
            }
        }
    }

    // ------------------------------------------------------------ reading sites

    fn work(&self) {
        loop {
            let job = {
                let mut q = self.queue.lock().unwrap();
                loop {
                    if self.stopped() {
                        return;
                    }
                    if let Some(j) = q.results.pop_front().or_else(|| q.others.pop_front()) {
                        q.active += 1;
                        break j;
                    }
                    if q.active == 0 && !q.searching {
                        return;
                    }
                    q = self.wake.wait_timeout(q, Duration::from_millis(200)).unwrap().0;
                }
            };
            // A malformed page must never end the search.
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &job {
                Job::Site(u, from, meta) => self.visit(u, *from, meta.clone()),
                Job::Company(company) => self.company(company),
            }));
            self.queue.lock().unwrap().active -= 1;
            self.wake.notify_all();
            self.send(Event::Checked(read.unwrap_or(false)));
        }
    }

    fn company(&self, company: &RegisterCompany) -> bool {
        use std::net::ToSocketAddrs;
        let meta = SiteMeta {
            phone: String::new(),
            socials: BTreeSet::new(),
            siret: company.siret.clone(),
            location: company.location.clone(),
        };
        for host in sources::likely_hosts(&company.name) {
            if self.stopped() {
                return false;
            }
            // Cheap test first: does that address exist at all?
            if (host.as_str(), 443).to_socket_addrs().map(|mut a| a.next().is_none()).unwrap_or(true) {
                continue;
            }
            {
                let mut q = self.queue.lock().unwrap();
                let visits = q.per_host.entry(host.clone()).or_insert(0);
                *visits += 1;
                if *visits > 1 {
                    return false;
                }
            }
            if let Ok(u) = Url::parse(&format!("https://{host}/")) {
                if self.visit(&u, From::Register, meta.clone()) {
                    return true;
                }
            }
        }
        false
    }

    /// Reads one website; false when there was nothing to read or it's about something else.
    fn visit(&self, start: &Url, from: From, mut meta: SiteMeta) -> bool {
        let rules = self.robots(start);
        let mut todo: Vec<(u32, Url)> = vec![(0, start.clone())];
        let mut seen: HashSet<String> = HashSet::new();
        let (mut timeouts, mut read) = (0, 0);
        let mut guessed = false;
        let mut name = String::new();
        let mut host = host_of(start);
        let mut hits: Vec<bool> = self.intent.as_ref().map_or(Vec::new(), |i| vec![false; i.notions.len()]);
        // Kept until the whole site is read: legal & contact details are often spread across pages.
        let mut mails: Vec<(String, String)> = Vec::new();

        while read < self.limits.pages_per_site && !self.stopped() {
            if todo.is_empty() {
                // No visible link to a contact page: try the two usual addresses.
                if guessed || read == 0 || seen.iter().any(|s| s.contains("contact")) {
                    break;
                }
                guessed = true;
                for p in ["/contact", "/mentions-legales"] {
                    if let Ok(u) = start.join(p) {
                        todo.push((1, u));
                    }
                }
            }
            let best = todo.iter().enumerate().min_by_key(|(_, t)| t.0).map(|(i, _)| i).expect("not empty");
            let (_, url) = todo.remove(best);
            if !seen.insert(url.as_str().trim_end_matches('/').to_string()) || !rules.allows(&url) {
                continue;
            }
            if read > 0 {
                self.rest(300);
            }
            let attempts = if from == From::Register && read == 0 { 1 } else { ATTEMPTS };
            let (html, at) = match self.fetch(&url, attempts) {
                Fetch::Page(h, u) => (h, u),
                Fetch::Timeout => {
                    timeouts += 1;
                    if timeouts >= TIMEOUTS_BEFORE_SKIP || read == 0 {
                        break;
                    }
                    continue;
                }
                Fetch::Nothing => {
                    if read == 0 && url.path() != "/" {
                        if let Ok(home) = url.join("/") {
                            todo.push((0, home));
                        }
                    }
                    continue;
                }
            };
            if !visitable(&at) || skipped_host(&host_of(&at)) {
                break;
            }
            host = host_of(&at);
            read += 1;
            seen.insert(at.as_str().trim_end_matches('/').to_string());
            let page = extract::read_page(&html, &at);
            if name.is_empty() {
                name = extract::display_name(&page, &host);
            }
            if meta.phone.is_empty() {
                if let Some(p) = page.phones.first() {
                    meta.phone = p.clone();
                }
            }
            for s in &page.socials {
                if meta.socials.len() < 6 {
                    meta.socials.insert(s.clone());
                }
            }
            if meta.siret.is_empty() {
                if let Some(s) = &page.siret {
                    meta.siret = s.clone();
                }
            }
            if meta.location.is_empty() {
                if let Some(loc) = &page.location {
                    meta.location = loc.clone();
                }
            }
            if let Some(i) = &self.intent {
                for (h, now) in hits.iter_mut().zip(i.hits(&page.text)) {
                    *h |= now;
                }
                // A site nobody's search returned must show from its first page that it's about the subject.
                if read == 1 && matches!(from, From::Link | From::Register) && !hits.iter().any(|h| *h) {
                    return false;
                }
            }
            for m in &page.emails {
                // "33…00contact@" glued to a phone number, next to the right one.
                // Same for leftovers of web encoding ("%3c" before the address).
                let bare = m.trim_start_matches(|c: char| c.is_ascii_digit());
                let coded = ["3c", "3e"].iter().find_map(|p| m.strip_prefix(p)).unwrap_or(m);
                if (bare == m || !page.emails.contains(bare)) && (coded == m || !page.emails.contains(coded)) {
                    mails.push((m.clone(), at.to_string()));
                }
            }
            if self.intent.is_none() {
                // Direct single-site crawl: emit early and re-emit enriched updates as legal/contact pages are read.
                self.report_peek(&mails, &host, &name, 1.0, from, &meta);
            }
            self.follow(from, &page, &host, &mut todo, &seen, read == 1);
        }
        // Same name, other business: the site never mentions the trade.
        if let (From::Register, Some(i), Some(place)) = (from, &self.intent, self.place_words.get()) {
            let trade_hit = |(word, hit): (&String, &bool)| place.contains(word) || *hit;
            if !i.subjects.iter().zip(&hits).all(trade_hit) {
                return false;
            }
        }
        let share = if hits.is_empty() { 1.0 } else { hits.iter().filter(|h| **h).count() as f32 / hits.len() as f32 };
        self.report(&mut mails, &host, &name, share, from, &meta);
        read > 0
    }

    fn report_peek(&self, mails: &[(String, String)], host: &str, name: &str, share: f32, from: From, meta: &SiteMeta) {
        let mut copy = mails.to_vec();
        self.report(&mut copy, host, name, share, from, meta);
    }

    fn report(&self, mails: &mut Vec<(String, String)>, host: &str, name: &str, share: f32, from: From, meta: &SiteMeta) {
        let socials_vec: Vec<String> = meta.socials.iter().cloned().collect();
        for (mail, page) in mails.drain(..) {
            let domain = mail.split('@').nth(1).unwrap_or("");
            let same = host == domain || host.ends_with(&format!(".{domain}")) || domain.ends_with(&format!(".{host}"));
            let trusted = same || FREE_MAIL.iter().any(|f| if f.ends_with('.') { domain.starts_with(f) } else { domain == *f });
            let sure = share >= 0.99;
            let rank = match from {
                // Nothing but the company name led here: accept only a full match.
                From::Register | From::Link if !sure => 1,
                _ if sure && trusted => 3,
                _ if sure || (trusted && share >= 0.66) => 2,
                _ => 1,
            };
            // On a directory the address belongs to someone else than the site itself.
            let (name, phone, socials, siret, location) = if trusted {
                (
                    name.to_string(),
                    meta.phone.clone(),
                    socials_vec.clone(),
                    meta.siret.clone(),
                    meta.location.clone(),
                )
            } else {
                (domain.to_string(), String::new(), Vec::new(), String::new(), String::new())
            };
            self.send(Event::Mail(Found { email: mail, name, page, rank, phone, socials, siret, location }));
        }
    }

    fn follow(&self, from: From, page: &Page, host: &str, todo: &mut Vec<(u32, Url)>, seen: &HashSet<String>, first: bool) {
        let one_site = self.intent.is_none();
        let mut outside = 0;
        for (u, label) in &page.links {
            if !visitable(u) {
                continue;
            }
            let h = host_of(u);
            if h == host {
                let key = u.as_str().trim_end_matches('/');
                if todo.len() > 400 || seen.contains(key) || todo.iter().any(|(_, t)| t.as_str().trim_end_matches('/') == key) {
                    continue;
                }
                let path = fold(u.path());
                let rank = CONTACT_WORDS.iter().position(|w| path.contains(w) || label.contains(w));
                let cost = match rank {
                    Some(r) => 1 + r as u32,
                    None if u.path() == "/" => 5,
                    // Ordinary pages: only when reading in depth.
                    None if one_site || self.limits.pages_per_site > 5 => 50 + path.matches('/').count() as u32,
                    None => continue,
                };
                todo.push((cost, u.clone()));
            } else if first && from == From::Search && outside < self.limits.external_per_page && !skipped_host(&h) {
                if let Ok(home) = u.join("/") {
                    if self.push(home, From::Link, SiteMeta::default()) {
                        outside += 1;
                    }
                }
            }
        }
    }

    fn fetch(&self, url: &Url, attempts: usize) -> Fetch {
        use ureq::ResponseExt;
        let mut timed_out = false;
        for attempt in 0..attempts {
            if self.stopped() {
                return Fetch::Nothing;
            }
            if attempt > 0 {
                self.rest(700);
            }
            let answer = self
                .agent
                .get(url.as_str())
                .header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5")
                .header("Accept-Language", "fr-FR,fr;q=0.9,en;q=0.6")
                .call();
            match answer {
                Ok(mut r) => {
                    let code = r.status().as_u16();
                    if matches!(code, 500 | 502 | 503 | 504) {
                        continue;
                    }
                    let html = r
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .is_none_or(|t| t.contains("html") || t.contains("text/plain"));
                    // 202 is how the search page says "prove you're human": treated as "no".
                    if code != 200 || !html {
                        return Fetch::Nothing;
                    }
                    let at = Url::parse(&r.get_uri().to_string()).unwrap_or_else(|_| url.clone());
                    match r.body_mut().with_config().limit(MAX_PAGE_BYTES).lossy_utf8(true).read_to_string() {
                        Ok(s) => return Fetch::Page(s, at),
                        Err(ureq::Error::Timeout(_)) => return Fetch::Timeout,
                        Err(_) => return Fetch::Nothing,
                    }
                }
                // Waiting again would only hold a reader for nothing.
                Err(ureq::Error::Timeout(_)) => {
                    timed_out = true;
                    break;
                }
                Err(ureq::Error::HostNotFound) => return Fetch::Nothing,
                Err(_) => {}
            }
        }
        if timed_out { Fetch::Timeout } else { Fetch::Nothing }
    }

    fn robots(&self, url: &Url) -> Robots {
        let Ok(address) = url.join("/robots.txt") else { return Robots::default() };
        match self.fetch(&address, 1) {
            Fetch::Page(text, _) => Robots::parse(&text),
            _ => Robots::default(),
        }
    }
}

/// The site's own rules for automatic visitors.
#[derive(Default)]
struct Robots(Vec<(bool, usize, Regex)>);

impl Robots {
    fn parse(text: &str) -> Self {
        static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new("#.*").unwrap());
        let mut rules = Vec::new();
        let (mut ours, mut in_header) = (false, false);
        for line in text.lines().take(3000) {
            let line = COMMENT.replace(line, "");
            let Some((k, v)) = line.split_once(':') else { continue };
            let (k, v) = (k.trim().to_lowercase(), v.trim());
            match k.as_str() {
                "user-agent" => {
                    ours = (in_header && ours) || v == "*";
                    in_header = true;
                }
                "allow" | "disallow" => {
                    in_header = false;
                    if ours && !v.is_empty() {
                        let body = regex::escape(v).replace(r"\*", ".*");
                        let body = body.strip_suffix(r"\$").map(|b| format!("{b}$")).unwrap_or(body);
                        if let Ok(r) = Regex::new(&format!("^{body}")) {
                            rules.push((k == "allow", v.len(), r));
                        }
                    }
                }
                _ => in_header = false,
            }
        }
        Self(rules)
    }

    fn allows(&self, u: &Url) -> bool {
        let path = match u.query() {
            Some(q) => format!("{}?{q}", u.path()),
            None => u.path().to_string(),
        };
        self.0.iter().filter(|r| r.2.is_match(&path)).max_by_key(|r| (r.1, r.0)).is_none_or(|r| r.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_rules_are_followed() {
        let r = Robots::parse("User-agent: *\nDisallow: /prive\nAllow: /prive/contact\nUser-agent: Autre\nDisallow: /");
        let u = |p: &str| Url::parse(&format!("https://a.fr{p}")).unwrap();
        assert!(r.allows(&u("/")));
        assert!(!r.allows(&u("/prive/x")));
        assert!(r.allows(&u("/prive/contact")));
    }

    #[test]
    fn only_public_useful_sites() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(!visitable(&u("http://192.168.1.1/")));
        assert!(!visitable(&u("http://localhost/")));
        assert!(!visitable(&u("https://a.fr/plan.pdf")));
        assert!(visitable(&u("https://a.fr/contact.html")));
        assert!(skipped_host("fr.linkedin.com") && skipped_host("google.fr") && !skipped_host("mesgoogles.fr"));
        assert!(!skipped_host("netflix.com"));
    }

    #[test]
    fn result_links_are_unwrapped() {
        let d = Url::parse("https://duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.studio.fr%2F&rut=1").unwrap();
        assert_eq!(unwrap_result(&d).unwrap().as_str(), "https://www.studio.fr/");
        assert!(unwrap_result(&Url::parse("https://duckduckgo.com/about").unwrap()).is_none());
    }
}
