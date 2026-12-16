//! Turns a plain sentence into search queries and relevance words.

/// Lower-case, accents removed.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' | 'õ' => 'o',
            'û' | 'ü' | 'ù' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Words that express the wish ("je cherche les mails de…"), not the target.
const WISH: &[&str] = &[
    "je", "j'ai", "cherche", "chercher", "recherche", "rechercher", "veux", "voudrais", "besoin", "trouve", "trouver",
    "trouves", "trouvez", "moi", "donne", "donner", "liste", "lister", "tous", "toutes", "tout", "toute", "mail",
    "mails", "email", "emails", "e-mail", "e-mails", "adresse", "adresses", "contact", "contacts", "contacter", "svp",
    "stp", "merci", "find", "all", "me", "the", "of", "for", "want", "search",
];
const SMALL: &[&str] = &[
    "a", "au", "aux", "de", "des", "du", "d", "l", "la", "le", "les", "un", "une", "et", "ou", "en", "dans", "sur",
    "pour", "par", "avec", "qui", "que", "font", "fait", "faire", "est", "sont", "pres", "chez", "in", "and", "to",
    "ma", "mon", "mes", "region", "ville", "autour",
];
/// Says nothing about the trade, so it doesn't count for relevance.
const GENERIC: &[&str] = &[
    "agence", "agences", "entreprise", "entreprises", "societe", "societes", "boite", "boites", "studio", "studios",
    "professionnel", "professionnels", "service", "services", "company", "agency",
];

const SYNONYMS: &[(&str, &[&str])] = &[
    ("tournage", &["production audiovisuelle", "production vidéo", "film", "cinéma"]),
    ("video", &["audiovisuel", "vidéaste", "production vidéo"]),
    ("videaste", &["production vidéo", "vidéo"]),
    ("audiovisuel", &["production vidéo", "film"]),
    ("film", &["production audiovisuelle", "cinéma"]),
    ("photographe", &["studio photo", "photographie"]),
    ("casting", &["figuration", "comédiens"]),
    ("mannequin", &["modèle", "casting"]),
    ("evenementiel", &["événement", "organisation d'événements", "réception"]),
    ("mariage", &["wedding planner", "réception"]),
    ("marketing", &["communication", "publicité"]),
    ("communication", &["publicité", "marketing"]),
    ("publicite", &["communication", "marketing"]),
    ("web", &["création de site internet", "digital"]),
    ("graphiste", &["design graphique", "identité visuelle"]),
    ("musique", &["label musical", "studio d'enregistrement"]),
    ("restaurant", &["brasserie", "bistrot", "traiteur"]),
    ("traiteur", &["réception", "buffet"]),
    ("hotel", &["hébergement", "chambre d'hôtes"]),
    ("immobilier", &["agence immobilière", "transaction location"]),
    ("immobiliere", &["immobilier", "transaction location"]),
    ("plombier", &["plomberie", "chauffagiste"]),
    ("electricien", &["électricité générale"]),
    ("menuisier", &["menuiserie", "ébéniste"]),
    ("peintre", &["peinture bâtiment"]),
    ("macon", &["maçonnerie", "rénovation"]),
    ("architecte", &["cabinet d'architecture", "maîtrise d'œuvre"]),
    ("avocat", &["cabinet d'avocats"]),
    ("comptable", &["expert-comptable", "cabinet comptable"]),
    ("coiffeur", &["salon de coiffure"]),
    ("dentiste", &["cabinet dentaire"]),
    ("garage", &["réparation automobile", "carrosserie"]),
    ("coach", &["coaching", "entraîneur"]),
    ("association", &["asso", "club"]),
    ("fleuriste", &["fleurs", "artisan fleuriste"]),
    ("transport", &["transporteur", "logistique"]),
    ("formation", &["organisme de formation", "centre de formation"]),
];

#[derive(Clone, Debug)]
pub struct Intent {
    #[cfg_attr(not(test), allow(dead_code))]
    pub core: String,
    /// Every word of the target, folded, in order.
    pub words: Vec<String>,
    /// The word behind each notion.
    pub subjects: Vec<String>,
    /// Each entry is one notion: any of its stems counts as a match.
    pub notions: Vec<Vec<String>>,
    pub variants: Vec<String>,
}

fn stem(w: &str) -> String {
    let w = w.trim_end_matches(['s', 'x']);
    let n = w.chars().count();
    let keep = if n > 6 { n - 2 } else { n };
    w.chars().take(keep).collect()
}

/// A word beginning with that stem; short stems only take a short ending ("film" -> "films", not "filmographie").
fn has_word(text: &str, stem: &str) -> bool {
    text.match_indices(stem).any(|(i, _)| {
        let starts = !text[..i].chars().next_back().is_some_and(char::is_alphanumeric);
        let tail = text[i + stem.len()..].chars().take_while(|c| c.is_alphanumeric()).take(4).count();
        starts && (stem.len() > 4 || tail <= 2)
    })
}

impl Intent {
    pub fn parse(text: &str) -> Self {
        let words: Vec<&str> = text.split_whitespace().collect();
        let bare = |w: &str| fold(w.trim_matches(|c: char| !c.is_alphanumeric()));
        let mut kept: Vec<&str> = words.iter().copied().filter(|w| !WISH.contains(&bare(w).as_str())).collect();
        // Linking words left dangling at either end ("les mails de …").
        while kept.first().is_some_and(|w| SMALL.contains(&bare(w).as_str())) {
            kept.remove(0);
        }
        while kept.last().is_some_and(|w| SMALL.contains(&bare(w).as_str())) {
            kept.pop();
        }
        if kept.is_empty() {
            kept = words;
        }
        let core = kept.join(" ").trim_matches(|c: char| ",.;:!?".contains(c)).to_string();

        let folded = fold(&core);
        let tokens: Vec<&str> = folded
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.len() > 1 && !SMALL.contains(t))
            .collect();
        let mut meaningful: Vec<&str> = tokens.iter().copied().filter(|t| !GENERIC.contains(t)).collect();
        if meaningful.is_empty() {
            meaningful = tokens.clone();
        }
        let synonyms = |t: &str| {
            SYNONYMS
                .iter()
                .find(|(k, _)| *k == t || *k == t.trim_end_matches(['s', 'x']))
                .map(|(_, v)| *v)
                .unwrap_or(&[])
        };
        let notions = meaningful
            .iter()
            .map(|t| {
                let mut n = vec![stem(t)];
                for s in synonyms(t) {
                    // the last word of the synonym is the telling one ("studio photo")
                    let f = fold(s);
                    if let Some(w) = f.split(|c: char| !c.is_alphanumeric()).next_back() {
                        n.push(stem(w));
                    }
                }
                n
            })
            .collect();

        let mut variants = vec![core.clone(), format!("{core} contact email")];
        // Swap the trade for its synonyms, keeping the rest (usually the place).
        for t in &meaningful {
            for s in synonyms(t) {
                let mut out: Vec<String> = vec![s.to_string()];
                out.extend(
                    core.split_whitespace()
                        .filter(|w| {
                            let b = bare(w);
                            b != *t && !GENERIC.contains(&b.as_str()) && !SMALL.contains(&b.as_str())
                        })
                        .map(str::to_string),
                );
                variants.push(out.join(" "));
            }
        }
        for extra in ["\"@gmail.com\"", "mentions légales", "annuaire", "nous contacter adresse mail"] {
            variants.push(format!("{core} {extra}"));
        }
        let mut seen = std::collections::HashSet::new();
        variants.retain(|v| seen.insert(fold(v)));
        let words = folded.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(str::to_string).collect();
        Self { core, words, subjects: meaningful.iter().map(|t| t.to_string()).collect(), notions, variants }
    }

    /// Which notions appear in a text already passed through `fold`.
    pub fn hits(&self, folded: &str) -> Vec<bool> {
        self.notions.iter().map(|n| n.iter().any(|s| has_word(folded, s))).collect()
    }
}

/// "www.site.fr", "https://site.fr/page": the person wants that one site.
pub fn as_site(text: &str) -> Option<url::Url> {
    let t = text.trim();
    if t.contains(char::is_whitespace) || t.contains('@') || !t.contains('.') {
        return None;
    }
    let full = if t.starts_with("http://") || t.starts_with("https://") { t.to_string() } else { format!("https://{t}") };
    let u = url::Url::parse(&full).ok()?;
    let tld = u.host_str()?.rsplit('.').next()?.to_string();
    crate::extract::known_tld(&tld).then_some(u)
}

/// Splits pasted lines or a `.txt`/`.csv` file into clean queries or website URLs.
pub fn split_batch(raw: &str) -> Vec<String> {
    const HEADERS: &[&str] = &[
        "url", "urls", "site", "sites", "website", "web", "domaine", "domain", "requete", "recherche", "query",
        "queries", "entreprise", "nom",
    ];
    let text = raw.trim_start_matches('\u{feff}');
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // If a line contains semicolons/tabs (CSV or inline batch), either extract URL cells or each query item.
        if line.contains(';') || line.contains('\t') {
            let cells: Vec<&str> = line
                .split([';', '\t'])
                .map(|c| c.trim().trim_matches('"').trim_matches('\''))
                .filter(|c| !c.is_empty())
                .collect();
            // If one of the cells is a website URL (e.g. a multi-column CSV row), pick the URL cell(s);
            // otherwise treat every cell as a separate search item (`traiteur bordeaux ; fleuriste nantes`).
            let url_cells: Vec<&str> = cells.iter().copied().filter(|c| as_site(c).is_some()).collect();
            let chosen = if !url_cells.is_empty() { url_cells } else { cells };
            for item in chosen {
                push_batch_item(item, HEADERS, &mut seen, &mut out);
            }
        } else if line.contains(',') && line.split(',').any(|c| as_site(c.trim().trim_matches('"')).is_some()) {
            for cell in line.split(',').map(|c| c.trim().trim_matches('"')) {
                if as_site(cell).is_some() {
                    push_batch_item(cell, HEADERS, &mut seen, &mut out);
                }
            }
        } else {
            push_batch_item(line.trim_matches('"'), HEADERS, &mut seen, &mut out);
        }
    }
    out
}

fn push_batch_item(item: &str, headers: &[&str], seen: &mut std::collections::HashSet<String>, out: &mut Vec<String>) {
    let cleaned = item.trim();
    if cleaned.is_empty() || cleaned.contains('@') {
        return;
    }
    let key = fold(cleaned);
    if headers.contains(&key.as_str()) {
        return;
    }
    if seen.insert(key) {
        out.push(cleaned.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_and_keywords_give_the_same_target() {
        assert_eq!(Intent::parse("agence de tournage marseille").core, "agence de tournage marseille");
        assert_eq!(
            Intent::parse("je cherche tous les mails des agences de tournage à Marseille").core,
            "agences de tournage à Marseille"
        );
    }

    #[test]
    fn relevance_uses_trade_and_place() {
        let i = Intent::parse("agence de tournage marseille");
        assert_eq!(i.hits(&fold("Société de production audiovisuelle à Marseille")), [true, true]);
        assert_eq!(i.hits(&fold("Agence immobilière à Lille, production de qualité")), [false, false]);
    }

    #[test]
    fn addresses_are_recognised() {
        assert!(as_site("www.exemple.fr").is_some());
        assert!(as_site("photographe lyon").is_none());
    }

    #[test]
    fn batch_splits_lines_semicolons_and_csv() {
        let input = "\u{feff}Entreprise;Site\n\"Studio Sud\";\"https://studio-sud.fr\"\nphotographe lyon; traiteur bordeaux\n# commentaire\nphotographe lyon";
        assert_eq!(
            split_batch(input),
            vec!["https://studio-sud.fr", "photographe lyon", "traiteur bordeaux"]
        );
    }
}
