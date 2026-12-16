//! Finds e-mail addresses, phone numbers, social profiles, and legal info in a page.
//! Rules: see MECHANICS.md.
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
    "votreemail", "votre-email", "your@", "you@", "nom@", "prenom.nom@", "prenom@", "name@", "votre@", "abc@",
    "contact@gmail.com", "email@gmail.com", "exemple@", "example@", "utilisateur@", "@xyz.com", "@email.", "@mail.fr",
    "john.doe@", "johndoe@", "jean.dupont@", "@godaddy.com", "@ovh.", "@ovhcloud.com", "@ionos.", "@o2switch.",
    "@gandi.net", "@infomaniak.", "@hostinger.", "@wordpress.", "@wix.com", "@squarespace.com", "@cnil.fr",
    "@google.com", "@googlegroups.com", "impallari@",
];

const FAKE_PHONES: &[&str] = &[
    "01 23 45 67 89",
    "00 00 00 00 00",
    "01 02 03 04 05",
    "06 00 00 00 00",
    "06 12 34 56 78",
    "01 00 00 00 00",
];

const SOCIAL_SKIP_PATHS: &[&str] = &[
    "/sharer", "/share", "/intent/", "/home", "/login", "/signin", "/signup", "/privacy", "/terms", "/policy",
    "/hashtag/", "/explore", "/watch", "/reel/", "/p/", "/status/", "/posts/", "/wix", "/wordpress", "/squarespace",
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
static TAGS_AROUND_AT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:</?(?:span|em|b|i|strong|wbr)[^>]*>)*(?:@|&#64;|&#x40;|&commat;|%40)(?:</?(?:span|em|b|i|strong|wbr)[^>]*>)*")
        .unwrap()
});
static FR_PHONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:(?:\+33|0033)[\s.\-]*(?:\(0\)[\s.\-]*)?[1-9]|0[1-79])(?:[\s.\-]\d{2}){4}").unwrap()
});
static SIRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:siret|siren)\s*[:n°#\-\s]*([0-9][0-9\s.\-]{7,18}[0-9])").unwrap()
});
static POSTCODE_CITY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b((?:0[1-9]|[1-8][0-9]|9[0-5]|97[1-6])[0-9]{3})\s+([A-ZÀÂÄÉÈÊËÎÏÔÖÙÛÜÇ][A-Za-zÀ-ÿ'\-]{2,}(?:[\s\-][A-ZÀÂÄÉÈÊËÎÏÔÖÙÛÜÇ][A-Za-zÀ-ÿ'\-]{1,}){0,3})").unwrap()
});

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

/// Normalizes a French or international phone number (`04 91 23 45 67`).
pub fn clean_phone(raw: &str) -> Option<String> {
    let decoded = percent_decode(raw.trim());
    let mut digits = String::new();
    let has_plus = decoded.trim_start().starts_with('+');
    for c in decoded.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        }
    }
    let local = if has_plus && digits.starts_with("330") && digits.len() == 12 {
        format!("0{}", &digits[3..])
    } else if (has_plus || digits.starts_with("0033")) && digits.starts_with("33") && digits.len() == 11 {
        format!("0{}", &digits[2..])
    } else if digits.starts_with("0033") && digits.len() == 13 {
        format!("0{}", &digits[4..])
    } else if digits.starts_with('0') && digits.len() == 10 {
        digits
    } else {
        return None;
    };
    let bytes = local.as_bytes();
    if bytes.len() != 10 || bytes[0] != b'0' || bytes[1] == b'0' || bytes[1] == b'8' {
        return None;
    }
    let formatted = format!(
        "{} {} {} {} {}",
        &local[0..2],
        &local[2..4],
        &local[4..6],
        &local[6..8],
        &local[8..10]
    );
    if FAKE_PHONES.contains(&formatted.as_str()) {
        return None;
    }
    // Reject all-identical pairs such as 04 44 44 44 44.
    if local[2..].chars().all(|c| c == local.as_bytes()[2] as char) {
        return None;
    }
    Some(formatted)
}

fn clean_social(u: &Url) -> Option<String> {
    let host = u.host_str()?.trim_start_matches("www.").trim_start_matches("fr.").trim_start_matches("m.").to_ascii_lowercase();
    let platform = match host.as_str() {
        "linkedin.com" => "linkedin.com",
        "instagram.com" => "instagram.com",
        "facebook.com" => "facebook.com",
        "twitter.com" | "x.com" => "x.com",
        "youtube.com" => "youtube.com",
        "tiktok.com" => "tiktok.com",
        _ => return None,
    };
    let path = u.path().trim_end_matches('/');
    if path.len() <= 1 {
        return None;
    }
    let low = path.to_ascii_lowercase();
    if SOCIAL_SKIP_PATHS.iter().any(|p| low.starts_with(p) || low.contains(p)) {
        return None;
    }
    Some(format!("https://{platform}{path}"))
}

fn extract_siret(text: &str) -> Option<String> {
    for cap in SIRET_RE.captures_iter(text) {
        let digits: String = cap[1].chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() == 14 {
            return Some(format!("{} {} {} {}", &digits[0..3], &digits[3..6], &digits[6..9], &digits[9..14]));
        } else if digits.len() == 9 {
            return Some(format!("{} {} {}", &digits[0..3], &digits[3..6], &digits[6..9]));
        }
    }
    None
}

fn extract_location(text: &str) -> Option<String> {
    const STOP_CITIES: &[&str] = &[
        "euros", "euro", "capital", "siret", "siren", "rcs", "cedex", "france", "telephone", "tel", "mail", "page",
    ];
    for cap in POSTCODE_CITY_RE.captures_iter(text) {
        let zip = &cap[1];
        let raw_city = cap[2].split_whitespace().take(3).collect::<Vec<_>>().join(" ");
        let folded = fold(&raw_city);
        if raw_city.len() >= 3 && !STOP_CITIES.iter().any(|s| folded.split_whitespace().any(|w| w == *s)) {
            return Some(format!("{zip} {raw_city}"));
        }
    }
    None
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
    pub phones: Vec<String>,
    pub socials: BTreeSet<String>,
    pub siret: Option<String>,
    pub location: Option<String>,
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
    let mut phones: Vec<String> = Vec::new();
    let mut socials = BTreeSet::new();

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
        } else if href.len() > 4 && href.is_char_boundary(4) && href[..4].eq_ignore_ascii_case("tel:") {
            if let Some(p) = clean_phone(&href[4..]) {
                if !phones.contains(&p) {
                    phones.push(p);
                }
            }
        } else if let Ok(mut u) = base.join(href) {
            if matches!(u.scheme(), "http" | "https") {
                u.set_fragment(None);
                if let Some(soc) = clean_social(&u) {
                    socials.insert(soc);
                }
                links.push((u, fold(a.text().collect::<String>().trim())));
            }
        }
    }

    for m in FR_PHONE.find_iter(&text) {
        let before_digit = text[..m.start()].chars().next_back().is_some_and(|c| c.is_ascii_digit());
        let after_digit = text[m.end()..].chars().next().is_some_and(|c| c.is_ascii_digit());
        if !before_digit && !after_digit {
            if let Some(p) = clean_phone(m.as_str()) {
                if !phones.contains(&p) {
                    phones.push(p);
                }
            }
        }
    }

    let siret = extract_siret(&text);
    let location = extract_location(&text);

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
    Page { title, site_name, emails, phones, socials, siret, location, links, text }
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

    #[test]
    fn enriches_phone_socials_siret_and_city() {
        let html = r#"
            <p>Appelez-nous au +33 (0)4 91 55 22 10 ou <a href="tel:0611223344">mobile</a></p>
            <p>SIRET : 812 345 678 00014 — 12 rue Paradis 13001 Marseille</p>
            <a href="https://fr.linkedin.com/company/studio-sud/">LinkedIn</a>
            <a href="https://www.instagram.com/studiosud/">Insta</a>
            <a href="https://www.facebook.com/sharer/sharer.php?u=x">Partager</a>
        "#;
        let p = read_page(html, &Url::parse("https://www.studio-sud.fr/").unwrap());
        assert_eq!(p.phones, vec!["06 11 22 33 44", "04 91 55 22 10"]);
        assert!(p.socials.contains("https://linkedin.com/company/studio-sud"));
        assert!(p.socials.contains("https://instagram.com/studiosud"));
        assert_eq!(p.socials.len(), 2);
        assert_eq!(p.siret.as_deref(), Some("812 345 678 00014"));
        assert_eq!(p.location.as_deref(), Some("13001 Marseille"));
    }
}
