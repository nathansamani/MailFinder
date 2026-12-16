//! Finds e-mail addresses in a page. Rules: see MECHANICS.md.
use crate::intent::fold;
use regex::Regex;
use scraper::{Html, Selector};
use std::collections::BTreeSet;
use std::sync::LazyLock;
use url::Url;

/// Longest part accepted on either side of the "@".
pub const MAX_PART: usize = 55;

const TLDS: &[&str] = &[
    "com", "net", "org", "museum", "name", "info", "edu", "pro", "biz", "mil", "arpa", "coop", "gov", "int", "aero",
    "jobs", "asia", "cat", "mobi", "tel", "travel", "agency", "app", "art", "audio", "band", "bar", "beer", "bike",
    "blog", "boutique", "build", "business", "bzh", "cab", "camera", "care", "casa", "center", "chat", "city", "clinic",
    "cloud", "club", "coach", "cafe", "company", "consulting", "corsica", "dance", "design", "dev", "digital", "dog",
    "earth", "eco", "education", "email", "events", "expert", "family", "fashion", "film", "finance", "fit", "fitness",
    "fun", "gallery", "garden", "global", "golf", "green", "group", "guide", "guru", "hair", "health", "hotel", "house",
    "immo", "ink", "international", "law", "legal", "life", "live", "ltd", "management", "marketing", "media", "menu",
    "movie", "music", "network", "news", "one", "online", "paris", "partners", "photo", "photography", "photos",
    "pictures", "pizza", "place", "plus", "press", "productions", "properties", "pub", "restaurant", "run", "sarl",
    "school", "services", "shop", "show", "site", "ski", "social", "solutions", "space", "sport", "store", "studio",
    "style", "surf", "systems", "taxi", "team", "tech", "theater", "tips", "today", "tools", "top", "tours", "training",
    "vet", "video", "vin", "vip", "vision", "website", "wedding", "wiki", "wine", "work", "works", "world", "xyz",
    "yoga", "zone", "alsace", "africa", "swiss", "london", "berlin", "agency", "bio", "link", "cool", "rocks", "tv",
];

pub fn known_tld(t: &str) -> bool {
    let t = t.to_ascii_lowercase();
    (t.len() == 2 && t.chars().all(|c| c.is_ascii_alphabetic()) && t != "js") || TLDS.contains(&t.as_str())
}

/// Addresses that are never a person or a company to write to.
const SKIP: &[&str] = &[
    "@example.", "@exemple.", "@domain.", "@domaine.", "@yourdomain", "@votredomaine", "@votresite", "@monsite",
    "@site.com", "@email.com", "@mail.com", "@company.com", "@yoursite", "@mysite", "@test.", "@adresse.", "@sentry",
    "sentry.io", "sentry-next", "wixpress.com", "@w3.org", "@schema.org", "@2x", "@3x", "noreply", "no-reply",
    "ne-pas-repondre", "nepasrepondre", "donotreply", "abuse@", "postmaster@", "mailer-daemon", "majordomo",
    "hostmaster@", "nospam", "antispam", "spamcop", "unsubscribe", "username@", "yourname", "votrenom", "votre.nom",
    "votreemail", "votre-email", "your@", "you@", "nom@", "prenom.nom@", "prenom@", "name@", "votre@", "abc@", "contact@gmail.com", "email@gmail.com", "exemple@", "example@", "utilisateur@", "@xyz.com", "@email.", "@mail.fr", "john.doe@", "johndoe@", "jean.dupont@",
    "@godaddy.com", "@ovh.", "@ovhcloud.com", "@ionos.", "@o2switch.", "@gandi.net", "@infomaniak.", "@hostinger.",
    "@wordpress.", "@wix.com", "@squarespace.com", "@cnil.fr", "@google.com", "@googlegroups.com", "impallari@",
];

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9][A-Za-z0-9._+\-]*@[A-Za-z0-9][A-Za-z0-9\-]*(?:\.[A-Za-z0-9\-]+)+").unwrap());
/// contact [at] site [point] fr, contact(arobase)site.fr …
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)([a-z0-9][a-z0-9._\-]*)\s*(?:[\[({<_]\s*(?:at|a|à|@|arobase|arobas|chez)\s*[\])}>_]|\sarobase\s)\s*([a-z0-9\-]+(?:\s*(?:[\[({<_]\s*(?:dot|point|\.)\s*[\])}>_]|\spoint\s|\.)\s*[a-z0-9\-]+)+)",
    )
    .unwrap()
});
static HIDDEN_DOT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*(?:[\[({<_]\s*(?:dot|point|\.)\s*[\])}>_]|\spoint\s)\s*").unwrap());
static TAGS_AROUND_AT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:</?(?:span|em|b|i|strong|wbr)[^>]*>)*(?:@|&#64;|&#x40;|&commat;|%40)(?:</?(?:span|em|b|i|strong|wbr)[^>]*>)*").unwrap());

pub fn clean(raw: &str) -> Option<String> {
    let mut s = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric()).to_string();
    for junk in ["u003e", "u003c", "u0022", "x22", "x27", "mailto", "%20"] {
        if s.len() > junk.len() && s[..junk.len()].eq_ignore_ascii_case(junk) {
            s = s[junk.len()..].trim_start_matches(|c: char| !c.is_ascii_alphanumeric()).to_string();
        }
    }
    let (local, domain) = s.split_once('@')?;
    let (head, tld) = domain.rsplit_once('.')?;
    let mut tld = tld.to_string();
    if !known_tld(&tld) {
        // Text glued to the address: "site.frTéléphone" -> "fr"
        let cut = tld.char_indices().skip(2).find(|(_, c)| c.is_ascii_uppercase() || c.is_ascii_digit())?.0;
        tld.truncate(cut);
        if !known_tld(&tld) {
            return None;
        }
    }
    let local = local.trim_end_matches('.');
    if local.is_empty() || local.len() > MAX_PART || head.len() + tld.len() + 1 > MAX_PART || local.contains("..") {
        return None;
    }
    if head.split('.').any(|p| p.is_empty() || p.starts_with('-') || p.ends_with('-')) {
        return None;
    }
    // Technical identifiers, not mailboxes.
    if local.len() >= 20 && local.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let mail = format!("{local}@{head}.{tld}").to_lowercase();
    (!SKIP.iter().any(|k| if k.ends_with('@') { mail.starts_with(k) } else { mail.contains(k) })).then_some(mail)
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B").replace('&', "%26")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

pub struct Page {
    pub title: String,
    pub site_name: String,
    pub emails: BTreeSet<String>,
    /// (absolute address, folded link text)
    pub links: Vec<(Url, String)>,
    /// Visible text, folded, for relevance.
    pub text: String,
}

pub fn read_page(html: &str, base: &Url) -> Page {
    static LINK: LazyLock<Selector> = LazyLock::new(|| Selector::parse("a[href]").unwrap());
    static TITLE: LazyLock<Selector> = LazyLock::new(|| Selector::parse("title").unwrap());
    static META: LazyLock<Selector> = LazyLock::new(|| Selector::parse("meta[content]").unwrap());

    let doc = Html::parse_document(html);
    let mut emails = BTreeSet::new();

    let mut text = String::new();
    for node in doc.tree.nodes() {
        if let Some(t) = node.value().as_text() {
            let hidden = node
                .parent()
                .and_then(|p| p.value().as_element().map(|e| matches!(e.name(), "script" | "style" | "noscript")))
                .unwrap_or(false);
            if !hidden {
                text.push_str(t);
                text.push(' ');
            }
        }
    }

    let mut links = Vec::new();
    for a in doc.select(&LINK) {
        let href = a.value().attr("href").unwrap_or("").trim();
        if href.len() > 7 && href.is_char_boundary(7) && href[..7].eq_ignore_ascii_case("mailto:") {
            let decoded = percent_decode(href[7..].split('?').next().unwrap_or(""));
            emails.extend(EMAIL.find_iter(&decoded).filter_map(|m| clean(m.as_str())));
        } else if let Ok(mut u) = base.join(href) {
            if matches!(u.scheme(), "http" | "https") {
                u.set_fragment(None);
                links.push((u, fold(a.text().collect::<String>().trim())));
            }
        }
    }

    let raw = TAGS_AROUND_AT.replace_all(html, "@");
    for source in [text.as_str(), raw.as_ref()] {
        emails.extend(EMAIL.find_iter(source).filter_map(|m| clean(m.as_str())));
    }
    for c in HIDDEN.captures_iter(&text) {
        let domain = HIDDEN_DOT.replace_all(&c[2], ".").replace(' ', "");
        emails.extend(clean(&format!("{}@{}", &c[1], domain)));
    }

    let title = doc.select(&TITLE).next().map(|t| t.text().collect::<String>()).unwrap_or_default();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut site_name = String::new();
    let mut description = String::new();
    for m in doc.select(&META) {
        let v = m.value();
        let content = v.attr("content").unwrap_or("").trim();
        if v.attr("property") == Some("og:site_name") {
            site_name = content.to_string();
        } else if v.attr("name").is_some_and(|n| n == "description" || n == "keywords") {
            description.push_str(content);
            description.push(' ');
        }
    }
    let text = fold(&format!("{title} {description} {text}"));
    Page { title, site_name, emails, links, text }
}

/// A readable name for the site: its declared name, else the part of the title that resembles its address.
pub fn display_name(page: &Page, host: &str) -> String {
    let label = host.trim_start_matches("www.").split('.').next().unwrap_or(host);
    let shorten = |s: &str| s.chars().take(60).collect::<String>().trim().to_string();
    if !page.site_name.is_empty() && !page.site_name.contains("://") {
        return shorten(&page.site_name);
    }
    let squash = |s: &str| fold(s).chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let key = squash(label);
    page.title
        .split(['|', '–', '—', '•', ':'])
        .flat_map(|p| p.split(" - "))
        .map(str::trim)
        .find(|p| {
            let s = squash(p);
            s.len() > 2 && (key.contains(&s) || s.contains(&key))
        })
        .map(shorten)
        .unwrap_or_else(|| host.trim_start_matches("www.").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mails(html: &str) -> Vec<String> {
        read_page(html, &Url::parse("https://www.studio-sud.fr/").unwrap()).emails.into_iter().collect()
    }

    #[test]
    fn ordinary_and_hidden_addresses() {
        assert_eq!(mails("<a href='mailto:Contact%40studio-sud.fr?subject=x'>écrire</a>"), ["contact@studio-sud.fr"]);
        assert_eq!(mails("<p>contact [at] studio-sud [point] fr</p>"), ["contact@studio-sud.fr"]);
        assert_eq!(mails("<p>contact(arobase)studio-sud.fr</p>"), ["contact@studio-sud.fr"]);
        assert_eq!(mails("<p>contact<span>@</span>studio-sud.fr</p>"), ["contact@studio-sud.fr"]);
        assert_eq!(mails("<p>contact&#64;studio-sud.fr.</p>"), ["contact@studio-sud.fr"]);
    }

    #[test]
    fn noise_is_dropped() {
        assert!(mails("<img src='logo@2x.png'> nom@exemple.fr noreply@studio-sud.fr").is_empty());
        assert!(mails("<script>'0123456789abcdef0123456789abcdef@o12.ingest.sentry.io'</script>").is_empty());
        assert_eq!(mails("<p>info@studio-sud.frTel</p>"), ["info@studio-sud.fr"]);
    }
}
