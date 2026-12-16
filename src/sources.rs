//! Where candidate websites come from: the official French company register,
//! OpenStreetMap and a web search page. All three accept automatic visitors.
use crate::intent::fold;
use serde_json::Value;

/// Trade word -> activity codes of the register (NAF rév. 2) and, when one exists, the OpenStreetMap tag.
const TRADES: &[(&[&str], &[&str], &str)] = &[
    (&["tournage", "audiovisuel", "video", "videaste", "film", "cinema", "cineaste", "clip"], &["59.11B", "59.11A", "59.11C", "59.12Z"], ""),
    (&["photographe", "photo", "photographie"], &["74.20Z"], "craft=photographer"),
    (&["restaurant", "brasserie", "bistrot", "pizzeria"], &["56.10A"], "amenity=restaurant"),
    (&["snack", "fastfood"], &["56.10C"], "amenity=fast_food"),
    (&["traiteur"], &["56.21Z"], "craft=caterer"),
    (&["bar", "cafe", "pub"], &["56.30Z"], "amenity=bar"),
    (&["hotel"], &["55.10Z"], "tourism=hotel"),
    (&["gite", "hote", "hebergement"], &["55.20Z"], "tourism=guest_house"),
    (&["camping"], &["55.30Z"], "tourism=camp_site"),
    (&["immobilier", "immobiliere"], &["68.31Z"], "office=estate_agent"),
    (&["plombier", "plomberie"], &["43.22A"], "craft=plumber"),
    (&["chauffagiste", "climatisation", "chauffage"], &["43.22B"], "craft=hvac"),
    (&["electricien", "electricite"], &["43.21A"], "craft=electrician"),
    (&["menuisier", "menuiserie", "ebeniste"], &["43.32A", "31.09B"], "craft=carpenter"),
    (&["serrurier", "serrurerie"], &["43.32B"], "shop=locksmith"),
    (&["peintre"], &["43.34Z"], "craft=painter"),
    (&["macon", "maconnerie"], &["43.99C"], "craft=builder"),
    (&["couvreur", "toiture"], &["43.91B"], "craft=roofer"),
    (&["carreleur", "carrelage"], &["43.33Z"], "craft=tiler"),
    (&["paysagiste", "jardinier"], &["81.30Z"], "craft=gardener"),
    (&["architecte", "architecture"], &["71.11Z"], "office=architect"),
    (&["avocat", "notaire"], &["69.10Z"], "office=lawyer"),
    (&["comptable", "comptabilite"], &["69.20Z"], "office=accountant"),
    (&["coiffeur", "coiffure", "barbier"], &["96.02A"], "shop=hairdresser"),
    (&["esthetique", "estheticienne", "beaute"], &["96.02B"], "shop=beauty"),
    (&["spa", "massage"], &["96.04Z"], "shop=massage"),
    (&["tatoueur", "tatouage"], &["96.09Z"], "shop=tattoo"),
    (&["dentiste", "dentaire"], &["86.23Z"], "amenity=dentist"),
    (&["veterinaire"], &["75.00Z"], "amenity=veterinary"),
    (&["kinesitherapeute", "kine"], &["86.90E"], "healthcare=physiotherapist"),
    (&["opticien", "optique"], &["47.78A"], "shop=optician"),
    (&["garage", "garagiste", "carrosserie", "carrossier"], &["45.20A"], "shop=car_repair"),
    (&["conduite", "autoecole"], &["85.53Z"], "amenity=driving_school"),
    (&["marketing", "communication", "publicite"], &["73.11Z"], "office=advertising_agency"),
    (&["web", "informatique", "developpeur", "logiciel"], &["62.01Z", "62.02A"], "office=it"),
    (&["graphiste", "graphisme", "design", "designer", "decorateur"], &["74.10Z"], "craft=graphic_design"),
    (&["musique", "enregistrement", "label"], &["59.20Z"], "studio=audio"),
    (&["spectacle", "theatre", "concert"], &["90.01Z", "90.02Z"], "amenity=theatre"),
    (&["evenementiel", "evenement", "seminaire", "mariage"], &["82.30Z"], "shop=party"),
    (&["fleuriste"], &["47.76Z"], "shop=florist"),
    (&["boulangerie", "boulanger"], &["10.71C"], "shop=bakery"),
    (&["patisserie", "patissier"], &["10.71D"], "shop=pastry"),
    (&["boucherie", "boucher"], &["47.22Z"], "shop=butcher"),
    (&["caviste"], &["47.25Z"], "shop=wine"),
    (&["librairie", "libraire"], &["47.61Z"], "shop=books"),
    (&["bijouterie", "bijoutier"], &["47.77Z"], "shop=jewelry"),
    (&["formation"], &["85.59A", "85.59B"], "office=educational_institution"),
    (&["fitness", "musculation"], &["93.13Z"], "leisure=fitness_centre"),
    (&["transporteur", "transport", "logistique"], &["49.41A", "49.41B"], "office=logistics"),
    (&["demenagement", "demenageur"], &["49.42Z"], "office=moving_company"),
    (&["taxi", "vtc"], &["49.32Z"], "office=taxi"),
    (&["nettoyage", "menage"], &["81.21Z", "81.22Z"], "craft=cleaning"),
    (&["gardiennage", "securite"], &["80.10Z"], "office=security"),
    (&["interim"], &["78.20Z"], "office=employment_agency"),
    (&["casting", "mannequin", "recrutement"], &["78.10Z"], "office=employment_agency"),
    (&["traducteur", "traduction"], &["74.30Z"], "office=translator"),
    (&["assurance"], &["66.22Z"], "office=insurance"),
    (&["voyage"], &["79.11Z"], "shop=travel_agency"),
    (&["imprimerie", "imprimeur"], &["18.12Z"], "craft=printer"),
    (&["conseil", "consultant"], &["70.22Z"], "office=consulting"),
];

pub struct Trade {
    pub codes: &'static [&'static str],
    pub tag: &'static str,
}

fn singular(w: &str) -> &str {
    w.trim_end_matches(['s', 'x'])
}

pub fn trade(words: &[String]) -> Option<Trade> {
    words.iter().find_map(|w| {
        TRADES
            .iter()
            .find(|(keys, _, _)| keys.iter().any(|k| singular(k) == singular(w)))
            .map(|(_, codes, tag)| Trade { codes, tag })
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    /// Words of the request that name the place.
    pub words: Vec<String>,
    /// Filter understood by the register.
    pub filter: (&'static str, String),
    /// Official code of the area, as OpenStreetMap stores it, and its level there.
    pub code: String,
    pub level: u8,
}

/// Groups of words that could name a place, longest and last first.
pub fn place_guesses(words: &[String]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for len in (1..=4.min(words.len())).rev() {
        for start in (0..=words.len() - len).rev() {
            let g = &words[start..start + len];
            if g.join("").len() >= 3 && trade(&[g[0].clone()]).is_none() {
                out.push(g.to_vec());
            }
        }
    }
    out
}

pub fn place_addresses(guess: &[String]) -> [(u8, String); 3] {
    let name: String = url::form_urlencoded::byte_serialize(guess.join(" ").as_bytes()).collect();
    let api = "https://geo.api.gouv.fr";
    [
        (8, format!("{api}/communes?nom={name}&boost=population&limit=5&fields=nom,code,population")),
        (6, format!("{api}/departements?nom={name}&limit=5&fields=nom,code")),
        (4, format!("{api}/regions?nom={name}&limit=5&fields=nom,code")),
    ]
}

pub fn read_place(guess: &[String], level: u8, answer: &Value) -> Option<Place> {
    let flat = |s: &str| fold(s).replace(['-', '\''], " ");
    let wanted = flat(&guess.join(" "));
    let hit = answer.as_array()?.iter().find(|c| c["nom"].as_str().is_some_and(|n| flat(n) == wanted))?;
    let code = hit["code"].as_str()?.to_string();
    // A hamlet sharing its name with an ordinary word isn't what people mean.
    if level == 8 && hit["population"].as_u64().unwrap_or(0) < 1500 {
        return None;
    }
    let filter = match level {
        8 => ("code_commune", match code.as_str() {
            // The three cities split into districts in the register.
            "13055" => (13201..=13216).map(|c| c.to_string()).collect::<Vec<_>>().join(","),
            "69123" => (69381..=69389).map(|c| c.to_string()).collect::<Vec<_>>().join(","),
            "75056" => (75101..=75120).map(|c| c.to_string()).collect::<Vec<_>>().join(","),
            c => c.to_string(),
        }),
        6 => ("departement", code.clone()),
        _ => ("region", code.clone()),
    };
    Some(Place { name: hit["nom"].as_str()?.to_string(), words: guess.to_vec(), filter, code, level })
}

pub fn register_address(codes: &[&str], words: Option<&str>, place: Option<&Place>, page: usize) -> String {
    let mut a = vec![
        ("etat_administratif", "A".to_string()),
        ("per_page", "25".into()),
        ("page", page.to_string()),
        ("minimal", "true".into()),
        ("include", "siege".into()),
    ];
    if !codes.is_empty() {
        a.push(("activite_principale", codes.join(",")));
    }
    if let Some(w) = words {
        a.push(("q", w.to_string()));
    }
    if let Some(p) = place {
        a.push((p.filter.0, p.filter.1.clone()));
    }
    url::Url::parse_with_params("https://recherche-entreprises.api.gouv.fr/search", a).expect("fixed address").to_string()
}

#[derive(Clone, Debug, Default)]
pub struct RegisterCompany {
    pub name: String,
    pub siret: String,
    pub location: String,
}

/// Companies in a register answer, and how many pages there are.
pub fn read_register(answer: &Value) -> (Vec<RegisterCompany>, usize) {
    let companies = answer["results"]
        .as_array()
        .map(|r| {
            r.iter()
                .filter_map(|c| {
                    let name = c["nom_complet"].as_str()?.to_string();
                    let raw_siret = c["siege"]["siret"].as_str().or_else(|| c["siren"].as_str()).unwrap_or("");
                    let siret = match raw_siret.len() {
                        14 => format!("{} {} {} {}", &raw_siret[0..3], &raw_siret[3..6], &raw_siret[6..9], &raw_siret[9..14]),
                        9 => format!("{} {} {}", &raw_siret[0..3], &raw_siret[3..6], &raw_siret[6..9]),
                        _ => raw_siret.to_string(),
                    };
                    let zip = c["siege"]["code_postal"].as_str().unwrap_or("");
                    let city = c["siege"]["libelle_commune"].as_str().unwrap_or("");
                    let location = match (zip.is_empty(), city.is_empty()) {
                        (false, false) => format!("{zip} {city}"),
                        (true, false) => city.to_string(),
                        _ => String::new(),
                    };
                    Some(RegisterCompany { name, siret, location })
                })
                .collect()
        })
        .unwrap_or_default();
    (companies, answer["total_pages"].as_u64().unwrap_or(0) as usize)
}

/// Website addresses a company of that name would most likely use.
pub fn likely_hosts(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let (main, rest) = name.split_once('(').unwrap_or((name, ""));
    parts.push(main.to_string());
    // Trade names are listed in brackets and say more than the legal name.
    for p in rest.split([',', '(', ')']) {
        if !p.trim().is_empty() {
            parts.insert(0, p.to_string());
        }
    }
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        let f = fold(&p);
        let w: Vec<&str> = f.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
        for label in [w.concat(), w.join("-")] {
            if (5..=40).contains(&label.len()) {
                for tld in ["fr", "com"] {
                    let h = format!("{label}.{tld}");
                    if !out.contains(&h) {
                        out.push(h);
                    }
                }
            }
        }
    }
    out.truncate(8);
    out
}

pub fn map_query(trade: &Trade, place: &Place) -> Option<String> {
    let (k, v) = trade.tag.split_once('=')?;
    let contact = r#"[~"^(contact:)?(email|website)$"~"."]"#;
    Some(format!(
        r#"[out:json][timeout:40];area["ref:INSEE"="{}"]["admin_level"="{}"]->.a;nwr(area.a)["{k}"="{v}"]{contact};out tags 600;"#,
        place.code, place.level
    ))
}

#[derive(Clone, Debug, Default)]
pub struct MapBusiness {
    pub name: String,
    pub email: Option<String>,
    pub website: Option<String>,
    pub phone: Option<String>,
    pub siret: Option<String>,
    pub location: Option<String>,
}

/// Businesses in an OpenStreetMap answer, with optional contact & address tags.
pub fn read_map(answer: &Value) -> Vec<MapBusiness> {
    let Some(list) = answer["elements"].as_array() else { return Vec::new() };
    list.iter()
        .map(|e| {
            let t = &e["tags"];
            let get = |k: &str| t[k].as_str().or_else(|| t[format!("contact:{k}").as_str()].as_str()).map(str::to_string);
            let zip = t["addr:postcode"].as_str().or_else(|| t["contact:postcode"].as_str()).unwrap_or("");
            let city = t["addr:city"].as_str().or_else(|| t["contact:city"].as_str()).unwrap_or("");
            let location = match (zip.is_empty(), city.is_empty()) {
                (false, false) => Some(format!("{zip} {city}")),
                (true, false) => Some(city.to_string()),
                _ => None,
            };
            MapBusiness {
                name: t["name"].as_str().unwrap_or("").to_string(),
                email: get("email"),
                website: get("website"),
                phone: get("phone").and_then(|p| crate::extract::clean_phone(&p)),
                siret: t["ref:FR:SIRET"].as_str().map(str::to_string),
                location,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<String> {
        s.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn trade_and_place_are_told_apart() {
        assert_eq!(trade(&w("agences tournages marseille")).unwrap().codes[0], "59.11B");
        assert!(trade(&w("marseille")).is_none());
        let g = place_guesses(&w("photographe aix en provence"));
        assert!(g.contains(&w("aix en provence")) && !g.iter().any(|x| x[0] == "photographe"));
        let v = serde_json::json!([{"nom": "Aix-en-Provence", "code": "13001", "population": 147000}]);
        assert_eq!(read_place(&w("aix en provence"), 8, &v).unwrap().filter, ("code_commune", "13001".to_string()));
        assert!(read_place(&w("aix"), 8, &v).is_none());
    }

    #[test]
    fn company_name_gives_addresses() {
        let h = likely_hosts("TOURNESOL PRODUCTIONS (LES VIDÉALISTES)");
        assert_eq!(h[0], "lesvidealistes.fr");
        assert!(h.contains(&"tournesol-productions.com".to_string()));
    }
}
