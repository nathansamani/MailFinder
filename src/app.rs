//! The window: natural or batch search, enriched contact table, live MX checks,
//! sorting, favorites, cross-search deduplication, light/dark theme, and multi-format exports.
use crate::engine::{self, Event, Found, Mode};
use crate::mx::{MxChecker, MxStatus};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, RichText, Sense, Stroke, vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Palette {
    ink: Color32,
    soft: Color32,
    line: Color32,
    paper: Color32,
    card: Color32,
    chip_bg: Color32,
    blue: Color32,
    blue_soft: Color32,
    green: Color32,
    amber: Color32,
    red: Color32,
}

impl Palette {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                ink: Color32::from_rgb(235, 240, 248),
                soft: Color32::from_rgb(148, 160, 180),
                line: Color32::from_rgb(50, 60, 76),
                paper: Color32::from_rgb(17, 21, 28),
                card: Color32::from_rgb(25, 31, 41),
                chip_bg: Color32::from_rgb(31, 38, 50),
                blue: Color32::from_rgb(76, 144, 255),
                blue_soft: Color32::from_rgb(30, 52, 92),
                green: Color32::from_rgb(46, 184, 120),
                amber: Color32::from_rgb(235, 168, 42),
                red: Color32::from_rgb(235, 88, 88),
            }
        } else {
            Self {
                ink: Color32::from_rgb(24, 32, 46),
                soft: Color32::from_rgb(98, 108, 124),
                line: Color32::from_rgb(222, 226, 232),
                paper: Color32::from_rgb(246, 247, 249),
                card: Color32::WHITE,
                chip_bg: Color32::WHITE,
                blue: Color32::from_rgb(28, 92, 200),
                blue_soft: Color32::from_rgb(229, 238, 252),
                green: Color32::from_rgb(22, 128, 80),
                amber: Color32::from_rgb(176, 112, 10),
                red: Color32::from_rgb(190, 48, 48),
            }
        }
    }
}

const EXAMPLES: [&str; 4] = [
    "agence de tournage marseille",
    "photographe mariage lyon",
    "traiteur bordeaux",
    "fleuriste nantes",
];
const HISTORY: usize = 25;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortCol {
    Favorite,
    Email,
    Company,
    Phone,
    Mx,
    Rank,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportFormat {
    Csv,
    Json,
    Txt,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Past {
    query: String,
    mails: Vec<Found>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Prefs {
    #[serde(default)]
    dark_mode: bool,
    #[serde(default)]
    favorites: HashSet<String>,
}

struct Run {
    rx: Receiver<Event>,
    stop: Arc<AtomicBool>,
    began: Instant,
}

pub struct App {
    input: String,
    batch_open: bool,
    batch_text: String,
    /// What the list on screen answers.
    shown: Option<String>,
    mode: Mode,
    dark_mode: bool,
    run: Option<Run>,
    mails: Vec<Found>,
    index: HashMap<String, usize>,
    favorites: HashSet<String>,
    selected: HashSet<String>,
    mx: MxChecker,
    sort_col: SortCol,
    sort_asc: bool,
    step: String,
    problem: Option<String>,
    queued: usize,
    checked: usize,
    sites: usize,
    took: Duration,
    filter: String,
    show_doubtful: bool,
    only_favorites: bool,
    only_valid_mx: bool,
    dedup_past: bool,
    note: Option<(String, Instant)>,
    past: Vec<Past>,
    focus_bar: bool,
    quiet: bool,
    shot: Option<String>,
    frames: u32,
}

fn data_folder() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("MailFinder"))
}

fn store() -> Option<PathBuf> {
    Some(data_folder()?.join("recherches.json"))
}

fn prefs_path() -> Option<PathBuf> {
    Some(data_folder()?.join("preferences.json"))
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shot: Option<String>,
        sample: bool,
        ask: Option<String>,
        force_dark: bool,
    ) -> Self {
        let quiet = shot.is_some();
        let prefs: Prefs = if quiet {
            Prefs::default()
        } else {
            prefs_path()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        };
        let dark_mode = force_dark || prefs.dark_mode;
        apply_style(&cc.egui_ctx, dark_mode);

        let past = if quiet {
            Vec::new()
        } else {
            store()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        };

        let ctx_mx = cc.egui_ctx.clone();
        let mx = MxChecker::new(move || ctx_mx.request_repaint_after(Duration::from_millis(120)));

        let mut app = Self {
            input: String::new(),
            batch_open: false,
            batch_text: String::new(),
            shown: None,
            mode: Mode::Fast,
            dark_mode,
            run: None,
            mails: Vec::new(),
            index: HashMap::new(),
            favorites: prefs.favorites,
            selected: HashSet::new(),
            mx,
            sort_col: SortCol::Rank,
            sort_asc: false,
            step: String::new(),
            problem: None,
            queued: 0,
            checked: 0,
            sites: 0,
            took: Duration::ZERO,
            filter: String::new(),
            show_doubtful: false,
            only_favorites: false,
            only_valid_mx: false,
            dedup_past: false,
            note: None,
            past,
            focus_bar: !quiet,
            quiet,
            shot,
            frames: 0,
        };
        if sample {
            app.sample();
        }
        if let Some(text) = ask {
            app.input = text;
            app.launch_input(&cc.egui_ctx);
        }
        app
    }

    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.dark_mode = !self.dark_mode;
        apply_style(ctx, self.dark_mode);
        self.save_prefs();
    }

    fn save_prefs(&self) {
        if self.quiet {
            return;
        }
        if let Some(p) = prefs_path() {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let prefs = Prefs {
                dark_mode: self.dark_mode,
                favorites: self.favorites.clone(),
            };
            if let Ok(bytes) = serde_json::to_vec_pretty(&prefs) {
                let _ = std::fs::write(p, bytes);
            }
        }
    }

    /// Made-up rows, to look at the list without searching.
    fn sample(&mut self) {
        self.input = EXAMPLES[0].into();
        self.shown = Some(self.input.clone());
        let rows = [
            ("Studio Exemple", "04 91 22 33 44", "13001 Marseille", "812 345 678 00014", vec!["https://linkedin.com/company/studio-exemple", "https://instagram.com/studioexemple"]),
            ("Films du Port", "04 91 55 10 20", "13002 Marseille", "521 987 654 00021", vec!["https://linkedin.com/company/films-du-port"]),
            ("Calanque Images", "06 14 28 57 90", "13008 Marseille", "", vec!["https://instagram.com/calanqueimages", "https://facebook.com/calanqueimages"]),
            ("Atelier Mistral", "04 91 80 12 34", "13006 Marseille", "799 112 233 00018", vec!["https://linkedin.com/company/atelier-mistral"]),
            ("Plan Large", "", "13007 Marseille", "", vec![]),
        ];
        for (i, (n, phone, loc, siret, soc)) in rows.iter().enumerate() {
            let host = n.to_lowercase().replace(' ', "-");
            for (k, who) in ["contact", "production"].iter().enumerate() {
                let rank = 3 - ((i + k) % 2) as u8;
                let email = format!("{who}@{host}.example");
                if i == 0 && k == 0 {
                    self.favorites.insert(email.clone());
                }
                self.add(Found {
                    email,
                    name: n.to_string(),
                    page: format!("https://{host}.example/contact"),
                    rank,
                    phone: (*phone).to_string(),
                    socials: soc.iter().map(|s| (*s).to_string()).collect(),
                    siret: (*siret).to_string(),
                    location: (*loc).to_string(),
                });
            }
        }
        (self.queued, self.checked, self.sites, self.took) = (300, 300, 72, Duration::from_secs(94));
    }

    fn add(&mut self, f: Found) {
        let _ = self.mx.status_of(&f.email);
        match self.index.get(&f.email).copied() {
            Some(i) => self.mails[i].merge_from(f),
            None => {
                self.index.insert(f.email.clone(), self.mails.len());
                self.mails.push(f);
            }
        }
    }

    fn clear(&mut self) {
        self.mails.clear();
        self.index.clear();
        self.selected.clear();
        self.filter.clear();
        self.problem = None;
        self.show_doubtful = false;
        self.only_favorites = false;
        (self.queued, self.checked, self.sites, self.took) = (0, 0, 0, Duration::ZERO);
    }

    fn launch_input(&mut self, ctx: &egui::Context) {
        let items = crate::intent::split_batch(&self.input);
        if items.is_empty() || self.run.is_some() {
            return;
        }
        let label = if items.len() == 1 {
            items[0].clone()
        } else {
            format!("Lot ({} recherches) : {}…", items.len(), items[0])
        };
        self.start_queries(items, label, ctx);
    }

    fn launch_batch(&mut self, ctx: &egui::Context) {
        let items = crate::intent::split_batch(&self.batch_text);
        if items.is_empty() || self.run.is_some() {
            self.say("Ajoutez au moins un site ou une recherche dans le lot.");
            return;
        }
        let label = if items.len() == 1 {
            items[0].clone()
        } else {
            format!("Lot ({} recherches) : {}…", items.len(), items[0])
        };
        self.batch_open = false;
        self.input = items.join(" ; ");
        self.start_queries(items, label, ctx);
    }

    fn import_batch_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Importer une liste de sites ou de recherches")
            .add_filter("Listes (TXT, CSV)", &["txt", "csv", "tsv"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(content) => {
                let items = crate::intent::split_batch(&content);
                if items.is_empty() {
                    self.say("Aucune requête ou adresse de site trouvée dans ce fichier.");
                } else {
                    if !self.batch_text.trim().is_empty() && !self.batch_text.ends_with('\n') {
                        self.batch_text.push('\n');
                    }
                    self.batch_text.push_str(&items.join("\n"));
                    self.batch_open = true;
                    self.say(format!("{} entrées importées.", items.len()));
                }
            }
            Err(e) => self.say(format!("Impossible de lire ce fichier : {e}")),
        }
    }

    fn start_queries(&mut self, queries: Vec<String>, label: String, ctx: &egui::Context) {
        self.clear();
        self.step = "Démarrage".into();
        self.shown = Some(label);
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = ctx.clone();
        engine::start_batch(queries, self.mode, stop.clone(), tx, move || {
            ctx.request_repaint_after(Duration::from_millis(100));
        });
        self.run = Some(Run { rx, stop, began: Instant::now() });
    }

    fn listen(&mut self, ctx: &egui::Context) {
        let Some(run) = &self.run else { return };
        self.took = run.began.elapsed();
        let news: Vec<Event> = run.rx.try_iter().collect();
        let mut over = false;
        for e in news {
            match e {
                Event::Step(s) => self.step = s,
                Event::Queued => self.queued += 1,
                Event::Checked(read) => {
                    self.checked += 1;
                    self.sites += read as usize;
                }
                Event::Mail(f) => self.add(f),
                Event::Problem(p) => self.problem = Some(p),
                Event::Done => over = true,
            }
        }
        if over {
            self.run = None;
            if self.sites == 0 && self.shown.as_deref().and_then(crate::intent::as_site).is_some() {
                self.problem = Some("Ce site n'a pas répondu, ou il refuse les visites automatiques. Vérifiez son adresse.".into());
            }
            self.remember();
        }
        ctx.request_repaint_after(Duration::from_millis(450));
    }

    fn remember(&mut self) {
        let Some(query) = self.shown.clone() else { return };
        if self.mails.is_empty() {
            return;
        }
        self.past.retain(|p| p.query != query);
        self.past.insert(0, Past { query, mails: self.mails.clone() });
        self.past.truncate(HISTORY);
        self.write_past();
    }

    fn write_past(&mut self) {
        if self.quiet {
            return;
        }
        let saved = store().is_some_and(|p| {
            p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
                && serde_json::to_vec(&self.past).is_ok_and(|b| std::fs::write(&p, b).is_ok())
        });
        if !saved {
            self.say("Cette recherche n'a pas pu être gardée sur l'ordinateur.");
        }
    }

    fn reopen(&mut self, i: usize) {
        let p = self.past[i].clone();
        self.clear();
        self.input = p.query.clone();
        self.shown = Some(p.query);
        for m in p.mails {
            self.add(m);
        }
    }

    fn say(&mut self, s: impl Into<String>) {
        self.note = Some((s.into(), Instant::now()));
    }

    /// Emails seen in *other* past searches (used for cross-search deduplication).
    fn previously_seen_emails(&self) -> HashSet<&str> {
        let current = self.shown.as_deref().unwrap_or("");
        let mut seen = HashSet::new();
        for p in &self.past {
            if p.query != current {
                for m in &p.mails {
                    seen.insert(m.email.as_str());
                }
            }
        }
        seen
    }

    fn visible(&self) -> Vec<usize> {
        let f = crate::intent::fold(self.filter.trim());
        let old = if self.dedup_past { self.previously_seen_emails() } else { HashSet::new() };

        let mut v: Vec<usize> = (0..self.mails.len())
            .filter(|&i| {
                let m = &self.mails[i];
                if !self.show_doubtful && m.rank <= 1 {
                    return false;
                }
                if self.only_favorites && !self.favorites.contains(&m.email) {
                    return false;
                }
                if self.dedup_past && old.contains(m.email.as_str()) {
                    return false;
                }
                let mx = self.mx.status_of(&m.email);
                if self.only_valid_mx && matches!(mx, MxStatus::Invalid) {
                    return false;
                }
                if !f.is_empty() {
                    let hay = crate::intent::fold(&format!(
                        "{} {} {} {} {} {}",
                        m.email, m.name, m.phone, m.location, m.siret, m.page
                    ));
                    if !hay.contains(&f) {
                        return false;
                    }
                }
                true
            })
            .collect();

        v.sort_by(|&a_idx, &b_idx| {
            let (a, b) = (&self.mails[a_idx], &self.mails[b_idx]);
            let ord = match self.sort_col {
                SortCol::Favorite => self
                    .favorites
                    .contains(&a.email)
                    .cmp(&self.favorites.contains(&b.email))
                    .then_with(|| a.rank.cmp(&b.rank)),
                SortCol::Email => a.email.cmp(&b.email),
                SortCol::Company => a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.email.cmp(&b.email)),
                SortCol::Phone => (!a.phone.is_empty()).cmp(&(!b.phone.is_empty())).then_with(|| a.phone.cmp(&b.phone)),
                SortCol::Mx => self.mx.cached(&a.email).sort_rank().cmp(&self.mx.cached(&b.email).sort_rank()),
                SortCol::Rank => a
                    .rank
                    .cmp(&b.rank)
                    .then_with(|| self.favorites.contains(&a.email).cmp(&self.favorites.contains(&b.email)))
                    .then_with(|| b.name.to_lowercase().cmp(&a.name.to_lowercase())),
            };
            if self.sort_asc { ord } else { ord.reverse() }
        });
        v
    }

    /// Rows targeted by Copy / Export: checked subset if any visible row is checked, else all visible rows.
    fn target_rows(&self, visible: &[usize]) -> Vec<usize> {
        let checked: Vec<usize> = visible
            .iter()
            .copied()
            .filter(|&i| self.selected.contains(&self.mails[i].email))
            .collect();
        if checked.is_empty() { visible.to_vec() } else { checked }
    }

    fn export(&mut self, rows: &[usize], format: ExportFormat) {
        let target = self.target_rows(rows);
        if target.is_empty() {
            return;
        }
        let label: String = self
            .shown
            .clone()
            .unwrap_or_default()
            .chars()
            .take(40)
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        let slug = label.trim_matches('-');
        let slug = if slug.is_empty() { "contacts" } else { slug };

        let (ext, filter_name) = match format {
            ExportFormat::Csv => ("csv", "Tableau CSV (Excel, Numbers)"),
            ExportFormat::Json => ("json", "Données JSON"),
            ExportFormat::Txt => ("txt", "Liste texte (un mail par ligne)"),
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Enregistrer les contacts")
            .set_file_name(format!("mails-{slug}.{ext}"))
            .add_filter(filter_name, &[ext])
            .save_file()
        else {
            return;
        };

        let items: Vec<(&Found, MxStatus, bool)> = target
            .iter()
            .map(|&i| {
                let m = &self.mails[i];
                (m, self.mx.cached(&m.email), self.favorites.contains(&m.email))
            })
            .collect();

        let payload = match format {
            ExportFormat::Csv => csv_enriched(&items),
            ExportFormat::Json => json_enriched(&items),
            ExportFormat::Txt => txt_plain(&items),
        };

        match std::fs::write(&path, payload) {
            Ok(()) => self.say(format!("{} enregistrés ({ext}).", count(target.len()))),
            Err(e) => self.say(format!("Le fichier n'a pas pu être enregistré : {e}")),
        }
    }

    fn toggle_sort(&mut self, col: SortCol) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = matches!(col, SortCol::Email | SortCol::Company);
        }
    }

    // -------------------------------------------------------------- drawing

    fn pal(&self) -> Palette {
        Palette::for_theme(self.dark_mode)
    }

    fn theme_button(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let label = if self.dark_mode { "☀ Clair" } else { "☾ Sombre" };
        let b = egui::Button::new(RichText::new(label).size(13.5).color(p.ink))
            .fill(p.chip_bg)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(8)
            .min_size(vec2(84.0, 32.0));
        if ui.add(b).on_hover_text("Basculer entre le thème clair et le thème sombre").clicked() {
            let ctx = ui.ctx().clone();
            self.toggle_theme(&ctx);
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.pal();
        let running = self.run.is_some();
        let (mut go, mut halt) = (false, false);
        ui.allocate_ui_with_layout(vec2(width, 50.0), Layout::left_to_right(Align::Center), |ui| {
            let button = 130.0;
            Frame::new()
                .fill(p.card)
                .stroke(Stroke::new(1.5, p.blue))
                .corner_radius(10)
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    let r = ui.add_enabled(
                        !running,
                        egui::TextEdit::singleline(&mut self.input)
                            .desired_width((width - button - 42.0).max(160.0))
                            .font(FontId::proportional(18.0))
                            .text_color(p.ink)
                            .frame(Frame::NONE)
                            .hint_text(RichText::new("Un métier et une ville, une URL, ou plusieurs séparés par « ; »").color(p.soft)),
                    );
                    if self.focus_bar {
                        r.request_focus();
                        self.focus_bar = false;
                    }
                    go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
            let (text, fill) = if running { ("Arrêter", p.red) } else { ("Trouver", p.blue) };
            let can = running || !self.input.trim().is_empty();
            let b = egui::Button::new(RichText::new(text).size(17.0).strong().color(Color32::WHITE))
                .fill(fill)
                .stroke(Stroke::NONE)
                .corner_radius(10)
                .min_size(vec2(button, 48.0));
            if ui.add_enabled(can, b).clicked() {
                match &self.run {
                    Some(r) => {
                        r.stop.store(true, Ordering::Relaxed);
                        halt = true;
                    }
                    None => go = true,
                }
            }
        });
        if halt {
            self.listen(&ui.ctx().clone());
            self.run = None;
            self.remember();
        }
        if go {
            self.launch_input(&ui.ctx().clone());
        }
    }

    fn batch_controls(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.add_enabled_ui(self.run.is_none(), |ui| {
            let b = egui::Button::new(
                RichText::new(if self.batch_open { "Fermer le lot" } else { "Recherche par lot" })
                    .size(13.5)
                    .color(if self.batch_open { p.blue } else { p.ink }),
            )
            .fill(if self.batch_open { p.blue_soft } else { p.chip_bg })
            .stroke(Stroke::new(1.0, if self.batch_open { p.blue } else { p.line }))
            .corner_radius(8)
            .min_size(vec2(0.0, 30.0));
            if ui.add(b).on_hover_text("Coller plusieurs sites ou requêtes à la suite").clicked() {
                self.batch_open = !self.batch_open;
            }

            let imp = egui::Button::new(RichText::new("Importer CSV / TXT…").size(13.5).color(p.ink))
                .fill(p.chip_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(8)
                .min_size(vec2(0.0, 30.0));
            if ui.add(imp).on_hover_text("Charger une liste d'URLs ou de recherches depuis un fichier").clicked() {
                self.import_batch_file();
            }
        });
    }

    fn batch_drawer(&mut self, ui: &mut egui::Ui, width: f32) {
        if !self.batch_open {
            return;
        }
        let p = self.pal();
        ui.add_space(10.0);
        Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width((width - 30.0).max(240.0));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Recherche par lot").strong().color(p.ink));
                    ui.label(RichText::new("— une URL ou une recherche par ligne").size(13.0).color(p.soft));
                });
                ui.add_space(6.0);
                Frame::new()
                    .fill(p.paper)
                    .stroke(Stroke::new(1.0, p.line))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.batch_text)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY)
                                .text_color(p.ink)
                                .frame(Frame::NONE)
                                .hint_text(
                                    "photographe mariage lyon\ntraiteur bordeaux\nhttps://www.exemple-studio.fr",
                                ),
                        );
                    });
                ui.add_space(8.0);
                let items = crate::intent::split_batch(&self.batch_text);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} entrée{} détectée{}",
                            items.len(),
                            if items.len() > 1 { "s" } else { "" },
                            if items.len() > 1 { "s" } else { "" }
                        ))
                        .size(13.5)
                        .color(p.soft),
                    );
                    if !self.batch_text.is_empty() && ui.button(RichText::new("Vider").size(13.0).color(p.soft)).clicked() {
                        self.batch_text.clear();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let go = egui::Button::new(RichText::new("Lancer le lot").strong().color(Color32::WHITE))
                            .fill(p.blue)
                            .stroke(Stroke::NONE)
                            .corner_radius(8)
                            .min_size(vec2(130.0, 34.0));
                        if ui.add_enabled(!items.is_empty() && self.run.is_none(), go).clicked() {
                            let ctx = ui.ctx().clone();
                            self.launch_batch(&ctx);
                        }
                    });
                });
            });
    }

    fn modes(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.add_enabled_ui(self.run.is_none(), |ui| {
            let mut choices = [
                (Mode::Fast, "Rapide", "Une à deux minutes : les 300 premières sociétés et leurs pages de contact."),
                (Mode::Detailed, "Approfondie", "Plusieurs minutes : jusqu'à 2 000 sociétés, plus de pages lues par site."),
            ];
            if ui.layout().prefer_right_to_left() {
                choices.reverse();
            }
            for (m, name, hint) in choices {
                let on = self.mode == m;
                let b = egui::Button::new(RichText::new(name).size(14.0).color(if on { p.blue } else { p.soft }))
                    .fill(if on { p.blue_soft } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(1.0, if on { p.blue } else { p.line }))
                    .corner_radius(8)
                    .min_size(vec2(0.0, 30.0));
                if ui.add(b).on_hover_text(hint).clicked() {
                    self.mode = m;
                }
            }
        });
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.theme_button(ui);
            });
        });

        let width = ui.available_width().min(760.0);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.14).max(16.0));
            ui.label(RichText::new("Quels mails cherchez-vous ?").size(32.0).strong().color(p.ink));
            ui.add_space(6.0);
            ui.label(
                RichText::new("Écrivez comme vous parlez. Mails, téléphones, réseaux sociaux, SIRET et vérification MX arrivent en direct.")
                    .size(15.5)
                    .color(p.soft),
            );
            ui.add_space(22.0);
            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                self.bar(ui, width);
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Recherche").color(p.soft));
                    self.modes(ui);
                    ui.add_space(8.0);
                    self.batch_controls(ui);
                });
                self.batch_drawer(ui, width);

                ui.add_space(24.0);
                ui.label(RichText::new("Essayez par exemple").color(p.soft));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for e in EXAMPLES {
                        if ui.add(chip(e, p)).clicked() {
                            self.input = e.into();
                            self.focus_bar = true;
                        }
                    }
                });
                if !self.past.is_empty() {
                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Vos recherches").color(p.soft));
                        if ui.button(RichText::new("Tout effacer").color(p.soft)).clicked() {
                            self.past.clear();
                            self.write_past();
                        }
                    });
                    ui.add_space(4.0);
                    let mut open = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, past_item) in self.past.iter().enumerate().take(10) {
                            let n = past_item.mails.iter().filter(|m| m.rank > 1).count();
                            if ui.add(chip(&format!("{}  ({n})", past_item.query), p)).clicked() {
                                open = Some(i);
                            }
                        }
                    });
                    if let Some(i) = open {
                        self.reopen(i);
                    }
                }
            });
        });
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let back = egui::Button::new(RichText::new("Accueil").size(15.0).color(p.ink))
                .fill(p.chip_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(8)
                .min_size(vec2(84.0, 48.0));
            if ui.add_enabled(self.run.is_none(), back).clicked() {
                self.shown = None;
                self.focus_bar = true;
            }
            self.bar(ui, (width - 196.0).max(260.0));
            self.theme_button(ui);
        });
        ui.add_space(8.0);

        let rows = self.visible();
        let doubtful = self.mails.iter().filter(|m| m.rank == 1).count();
        let good = self.mails.len().saturating_sub(doubtful);
        let fav_count = self.mails.iter().filter(|m| self.favorites.contains(&m.email)).count();

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(count(good)).size(22.0).strong().color(p.ink));
            ui.add_space(6.0);
            let t = self.took.as_secs();
            let sites = if self.sites > 1 {
                format!("{} sites lus", self.sites)
            } else {
                format!("{} site lu", self.sites)
            };
            if self.run.is_some() {
                ui.add(egui::Spinner::new().size(16.0).color(p.blue));
                ui.label(RichText::new(format!("{}  ·  {}  ·  {}:{:02}", self.step, sites, t / 60, t % 60)).color(p.soft));
            } else if self.sites > 0 {
                ui.label(RichText::new(format!("{sites} en {}:{:02}", t / 60, t % 60)).color(p.soft));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.modes(ui);
                self.batch_controls(ui);
            });
        });
        self.batch_drawer(ui, width);

        if self.run.is_some() {
            let done = if self.queued == 0 { 0.0 } else { (self.checked as f32 / self.queued as f32).clamp(0.0, 1.0) };
            ui.add(egui::ProgressBar::new(done).desired_height(5.0).fill(p.blue).corner_radius(3));
        }
        ui.add_space(6.0);
        if let Some(prob) = &self.problem {
            ui.label(RichText::new(prob).color(p.red));
        }

        // Filter & Export toolbar
        ui.horizontal_wrapped(|ui| {
            Frame::new()
                .fill(p.card)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .desired_width(210.0)
                            .text_color(p.ink)
                            .frame(Frame::NONE)
                            .hint_text(RichText::new("Filtrer (mail, société, ville, tél…)").color(p.soft)),
                    );
                });

            if fav_count > 0 {
                let on = self.only_favorites;
                let fb = egui::Button::new(
                    RichText::new(format!("★ Favoris ({fav_count})"))
                        .size(13.5)
                        .color(if on { p.amber } else { p.soft }),
                )
                .fill(if on { p.card } else { Color32::TRANSPARENT })
                .stroke(Stroke::new(1.0, if on { p.amber } else { p.line }))
                .corner_radius(8);
                if ui.add(fb).clicked() {
                    self.only_favorites = !self.only_favorites;
                }
            }

            ui.checkbox(&mut self.only_valid_mx, RichText::new("Exclure MX invalides").size(13.5).color(p.soft))
                .on_hover_text("Masquer les domaines sans serveur mail actif");

            if self.past.len() > 1 {
                ui.checkbox(&mut self.dedup_past, RichText::new("Nouveaux uniquement").size(13.5).color(p.soft))
                    .on_hover_text("Masquer les adresses déjà trouvées lors de vos recherches précédentes");
            }

            if doubtful > 0 {
                ui.checkbox(
                    &mut self.show_doubtful,
                    RichText::new(format!("À vérifier ({doubtful})")).size(13.5).color(p.soft),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let target = self.target_rows(&rows);
                let some = !target.is_empty();
                let sel_count = rows.iter().filter(|&&i| self.selected.contains(&self.mails[i].email)).count();
                let suffix = if sel_count > 0 { format!(" ({sel_count})") } else { String::new() };

                let btn_txt = egui::Button::new(RichText::new("TXT").size(13.5).color(p.ink))
                    .fill(p.chip_bg)
                    .stroke(Stroke::new(1.0, p.line))
                    .corner_radius(8)
                    .min_size(vec2(52.0, 34.0));
                if ui.add_enabled(some, btn_txt).on_hover_text("Exporter un mail par ligne (.txt)").clicked() {
                    self.export(&rows, ExportFormat::Txt);
                }

                let btn_json = egui::Button::new(RichText::new("JSON").size(13.5).color(p.ink))
                    .fill(p.chip_bg)
                    .stroke(Stroke::new(1.0, p.line))
                    .corner_radius(8)
                    .min_size(vec2(60.0, 34.0));
                if ui
                    .add_enabled(some, btn_json)
                    .on_hover_text("Exporter toutes les données enrichies au format JSON")
                    .clicked()
                {
                    self.export(&rows, ExportFormat::Json);
                }

                let btn_csv = egui::Button::new(
                    RichText::new(format!("Exporter CSV{suffix}")).color(Color32::WHITE).strong(),
                )
                .fill(p.green)
                .stroke(Stroke::NONE)
                .corner_radius(8)
                .min_size(vec2(142.0, 34.0));
                if ui
                    .add_enabled(some, btn_csv)
                    .on_hover_text("Exporter vers Excel / Numbers avec téléphone, SIRET, réseaux et statut MX")
                    .clicked()
                {
                    self.export(&rows, ExportFormat::Csv);
                }

                let copy = egui::Button::new(RichText::new(format!("Copier{suffix}")).color(p.ink))
                    .fill(p.chip_bg)
                    .stroke(Stroke::new(1.0, p.line))
                    .corner_radius(8)
                    .min_size(vec2(96.0, 34.0));
                if ui.add_enabled(some, copy).on_hover_text("Un mail par ligne, prêt à coller").clicked() {
                    let all: Vec<&str> = target.iter().map(|&i| self.mails[i].email.as_str()).collect();
                    ui.ctx().copy_text(all.join("\n"));
                    self.say(format!("{} copiés.", count(target.len())));
                }
            });
        });
        ui.add_space(8.0);

        if rows.is_empty() {
            let text = if self.run.is_some() {
                "Les premiers mails arrivent en général au bout de quelques secondes."
            } else if !self.filter.is_empty() || self.only_favorites || self.only_valid_mx || self.dedup_past {
                "Aucun contact ne correspond aux filtres actifs."
            } else if doubtful > 0 {
                "Rien de sûr pour cette recherche. Cochez « À vérifier » ci-dessus pour voir les adresses incertaines."
            } else {
                "Aucun mail trouvé. Essayez un métier plus courant, une ville plus grande, ou la recherche approfondie."
            };
            ui.add_space(60.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(text).size(16.0).color(p.soft)));
            return;
        }
        Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| self.table(ui, &rows));
    }

    fn sort_header(&mut self, ui: &mut egui::Ui, label: &str, col: SortCol) {
        let p = self.pal();
        let active = self.sort_col == col;
        let arrow = if !active {
            ""
        } else if self.sort_asc {
            " ↑"
        } else {
            " ↓"
        };
        let text = RichText::new(format!("{label}{arrow}"))
            .size(13.0)
            .strong()
            .color(if active { p.blue } else { p.soft });
        if ui
            .add(egui::Button::new(text).frame(false))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Cliquer pour trier")
            .clicked()
        {
            self.toggle_sort(col);
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, rows: &[usize]) {
        let p = self.pal();
        let mut remove = None;
        let mut copied: Option<(String, &str)> = None;
        let mut toggle_fav: Option<String> = None;
        let mut toggle_sel: Option<String> = None;
        let mut toggle_all = false;

        let all_checked = !rows.is_empty() && rows.iter().all(|&i| self.selected.contains(&self.mails[i].email));
        let w = ui.available_width();

        TableBuilder::new(ui)
            .striped(false)
            .auto_shrink([false, false])
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(26.0))
            .column(Column::exact(28.0))
            .column(Column::exact((w * 0.24).max(170.0)).clip(true))
            .column(Column::exact((w * 0.21).max(150.0)).clip(true))
            .column(Column::exact(118.0).clip(true))
            .column(Column::remainder().clip(true))
            .column(Column::exact(84.0))
            .column(Column::exact(92.0))
            .column(Column::exact(58.0))
            .header(30.0, |mut h| {
                h.col(|ui| {
                    let mut c = all_checked;
                    if ui.checkbox(&mut c, "").on_hover_text("Tout sélectionner / désélectionner").changed() {
                        toggle_all = true;
                    }
                });
                h.col(|ui| self.sort_header(ui, "★", SortCol::Favorite));
                h.col(|ui| self.sort_header(ui, "Mail", SortCol::Email));
                h.col(|ui| self.sort_header(ui, "Entreprise & Infos", SortCol::Company));
                h.col(|ui| self.sort_header(ui, "Téléphone", SortCol::Phone));
                h.col(|ui| {
                    ui.label(RichText::new("Réseaux & Site").size(13.0).strong().color(p.soft));
                });
                h.col(|ui| self.sort_header(ui, "MX", SortCol::Mx));
                h.col(|ui| self.sort_header(ui, "Pertinence", SortCol::Rank));
                h.col(|_ui| {});
            })
            .body(|body| {
                body.rows(36.0, rows.len(), |mut row| {
                    let i = rows[row.index()];
                    let m = &self.mails[i];
                    let is_fav = self.favorites.contains(&m.email);
                    let is_sel = self.selected.contains(&m.email);
                    let mx_status = self.mx.status_of(&m.email);

                    row.col(|ui| {
                        let mut c = is_sel;
                        if ui.checkbox(&mut c, "").changed() {
                            toggle_sel = Some(m.email.clone());
                        }
                    });

                    row.col(|ui| {
                        let star = if is_fav { "★" } else { "☆" };
                        let col = if is_fav { p.amber } else { p.soft };
                        if ui
                            .add(egui::Button::new(RichText::new(star).size(16.0).color(col)).frame(false))
                            .on_hover_text("Ajouter / retirer des favoris")
                            .clicked()
                        {
                            toggle_fav = Some(m.email.clone());
                        }
                    });

                    row.col(|ui| {
                        let l = egui::Label::new(RichText::new(&m.email).size(14.5).color(p.ink))
                            .truncate()
                            .sense(Sense::click());
                        if ui
                            .add(l)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Cliquer pour copier l'adresse e-mail")
                            .clicked()
                        {
                            copied = Some((m.email.clone(), "copié"));
                        }
                    });

                    row.col(|ui| {
                        let subtitle = match (!m.location.is_empty(), !m.siret.is_empty()) {
                            (true, true) => format!("{} · {}", m.name, m.location),
                            (true, false) => format!("{} · {}", m.name, m.location),
                            (false, true) => format!("{} · SIRET {}", m.name, m.siret),
                            (false, false) => m.name.clone(),
                        };
                        let mut hover = m.name.clone();
                        if !m.location.is_empty() {
                            hover.push_str(&format!("\nVille : {}", m.location));
                        }
                        if !m.siret.is_empty() {
                            hover.push_str(&format!("\nSIRET / SIREN : {}", m.siret));
                        }
                        ui.add(egui::Label::new(RichText::new(subtitle).size(14.0).color(p.ink)).truncate())
                            .on_hover_text(hover);
                    });

                    row.col(|ui| {
                        if m.phone.is_empty() {
                            ui.label(RichText::new("—").color(p.soft));
                        } else {
                            let l = egui::Label::new(RichText::new(&m.phone).size(13.5).color(p.ink))
                                .truncate()
                                .sense(Sense::click());
                            if ui
                                .add(l)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Cliquer pour copier le numéro")
                                .clicked()
                            {
                                copied = Some((m.phone.clone(), "copié"));
                            }
                        }
                    });

                    row.col(|ui| {
                        for soc in m.socials.iter().take(3) {
                            let tag = social_badge(soc);
                            let b = egui::Button::new(RichText::new(tag).size(11.5).strong().color(p.blue))
                                .fill(p.blue_soft)
                                .stroke(Stroke::NONE)
                                .corner_radius(5)
                                .min_size(vec2(24.0, 22.0));
                            if ui
                                .add(b)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(soc)
                                .clicked()
                            {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(soc));
                            }
                        }
                        let short = m
                            .page
                            .split("://")
                            .nth(1)
                            .unwrap_or(&m.page)
                            .trim_start_matches("www.")
                            .trim_end_matches('/');
                        let l = egui::Label::new(RichText::new(short).size(13.5).color(p.blue))
                            .truncate()
                            .sense(Sense::click());
                        if ui
                            .add(l)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Ouvrir la page source")
                            .clicked()
                        {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&m.page));
                        }
                    });

                    row.col(|ui| {
                        let col = match mx_status {
                            MxStatus::Valid => p.green,
                            MxStatus::FallbackA => p.blue,
                            MxStatus::Invalid => p.red,
                            MxStatus::Unknown => p.amber,
                            MxStatus::Pending => p.soft,
                        };
                        ui.label(RichText::new(mx_status.label()).size(13.0).color(col));
                    });

                    row.col(|ui| {
                        let (t, c) = match m.rank {
                            3 => ("Très bien", p.green),
                            2 => ("Bien", p.blue),
                            _ => ("À vérifier", p.amber),
                        };
                        ui.label(RichText::new(t).size(13.5).color(c));
                    });

                    row.col(|ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("Retirer").size(13.0).color(p.soft)).frame(false))
                            .on_hover_text("Retirer de la liste")
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
                });
            });

        if toggle_all {
            if all_checked {
                for &i in rows {
                    self.selected.remove(&self.mails[i].email);
                }
            } else {
                for &i in rows {
                    self.selected.insert(self.mails[i].email.clone());
                }
            }
        }
        if let Some(email) = toggle_sel {
            if !self.selected.remove(&email) {
                self.selected.insert(email);
            }
        }
        if let Some(email) = toggle_fav {
            if !self.favorites.remove(&email) {
                self.favorites.insert(email);
            }
            self.save_prefs();
        }
        if let Some((val, verb)) = copied {
            ui.ctx().copy_text(val.clone());
            self.say(format!("{val} {verb}."));
        }
        if let Some(i) = remove {
            let email = self.mails[i].email.clone();
            self.selected.remove(&email);
            self.mails.remove(i);
            self.index = self.mails.iter().enumerate().map(|(i, m)| (m.email.clone(), i)).collect();
            if self.run.is_none() {
                self.remember();
            }
        }
    }

    fn picture(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        let Some(path) = self.shot.clone() else { return };
        self.frames += 1;
        if self.frames >= 120 && self.run.is_none() {
            self.shot = None;
            ctx.request_screenshot(move |im| {
                let bytes: Vec<u8> = im.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Some(dir) = std::path::Path::new(&path).parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let saved = image::save_buffer(
                    &path,
                    &bytes,
                    im.resolution()[0] as u32,
                    im.resolution()[1] as u32,
                    image::ColorType::Rgba8,
                );
                if let Err(e) = &saved {
                    eprintln!("{e}");
                }
                std::process::exit(if saved.is_ok() { 0 } else { 1 });
            });
        }
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = self.pal();
        self.listen(&ctx);
        egui::Panel::bottom("bas")
            .show_separator_line(false)
            .frame(Frame::new().fill(p.paper).inner_margin(Margin::symmetric(24, 10)))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Adresses publiées par les entreprises elles-mêmes. Si vous leur écrivez : dites qui vous êtes et proposez toujours de se désinscrire.")
                        .size(12.5)
                        .color(p.soft),
                );
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.paper).inner_margin(Margin {
                left: 24,
                right: 24,
                top: 16,
                bottom: 4,
            }))
            .show(ui, |ui| {
                if self.shown.is_some() {
                    self.results(ui);
                } else {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.home(ui));
                }
            });
        if let Some((text, at)) = &self.note {
            let left = Duration::from_secs(4).saturating_sub(at.elapsed());
            if left.is_zero() {
                self.note = None;
            } else {
                egui::Area::new(egui::Id::unique("note"))
                    .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -48.0))
                    .show(&ctx, |ui| {
                        Frame::new()
                            .fill(if self.dark_mode { Color32::from_rgb(42, 52, 68) } else { p.ink })
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.label(RichText::new(text).color(Color32::WHITE));
                            });
                    });
                ctx.request_repaint_after(left);
            }
        }
        if self.quiet {
            self.picture(&ctx);
        }
    }

    fn on_exit(&mut self) {
        if let Some(r) = self.run.take() {
            r.stop.store(true, Ordering::Relaxed);
            for e in r.rx.try_iter() {
                if let Event::Mail(f) = e {
                    self.add(f);
                }
            }
            self.remember();
        }
        self.save_prefs();
    }
}

fn social_badge(url: &str) -> &'static str {
    if url.contains("linkedin.com") {
        "in"
    } else if url.contains("instagram.com") {
        "IG"
    } else if url.contains("facebook.com") {
        "FB"
    } else if url.contains("x.com") || url.contains("twitter.com") {
        "X"
    } else if url.contains("youtube.com") {
        "YT"
    } else {
        "Web"
    }
}

fn count(n: usize) -> String {
    format!("{n} mail{}", if n > 1 { "s" } else { "" })
}

fn chip(text: &str, p: Palette) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).size(14.0).color(p.ink))
        .fill(p.chip_bg)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(8)
        .min_size(vec2(0.0, 32.0))
}

fn rank_label(rank: u8) -> &'static str {
    ["", "À vérifier", "Bien", "Très bien"][rank.min(3) as usize]
}

/// Semicolons and a byte-order mark: opens directly in a French Excel, accents intact.
fn csv_enriched(rows: &[(&Found, MxStatus, bool)]) -> String {
    let cell = |s: &str| {
        let s = if s.starts_with(['=', '+', '-', '@']) {
            format!("'{s}")
        } else {
            s.to_string()
        };
        format!("\"{}\"", s.replace('"', "\"\""))
    };
    let mut out = String::from(
        "\u{feff}Mail;Entreprise;Téléphone;Ville;SIRET;Réseaux sociaux;Statut MX;Page;Correspondance;Favori\r\n",
    );
    for (m, mx, fav) in rows {
        let socials = m.socials.join(" | ");
        out.push_str(
            &[
                cell(&m.email),
                cell(&m.name),
                cell(&m.phone),
                cell(&m.location),
                cell(&m.siret),
                cell(&socials),
                cell(mx.label()),
                cell(&m.page),
                cell(rank_label(m.rank)),
                cell(if *fav { "Oui" } else { "Non" }),
            ]
            .join(";"),
        );
        out.push_str("\r\n");
    }
    out
}

fn json_enriched(rows: &[(&Found, MxStatus, bool)]) -> String {
    let list: Vec<serde_json::Value> = rows
        .iter()
        .map(|(m, mx, fav)| {
            serde_json::json!({
                "email": m.email,
                "name": m.name,
                "phone": m.phone,
                "location": m.location,
                "siret": m.siret,
                "socials": m.socials,
                "mx_status": mx.label(),
                "page": m.page,
                "relevance": rank_label(m.rank),
                "rank": m.rank,
                "favorite": fav,
            })
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".into())
}

fn txt_plain(rows: &[(&Found, MxStatus, bool)]) -> String {
    rows.iter().map(|(m, _, _)| m.email.as_str()).collect::<Vec<_>>().join("\n") + "\n"
}

fn apply_style(ctx: &egui::Context, dark: bool) {
    let p = Palette::for_theme(dark);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        s.visuals.panel_fill = p.paper;
        s.visuals.window_fill = p.card;
        s.visuals.override_text_color = None;
        s.visuals.selection.bg_fill = if dark {
            Color32::from_rgb(48, 92, 168)
        } else {
            Color32::from_rgb(190, 214, 250)
        };
        s.visuals.selection.stroke = Stroke::new(1.0, p.ink);
        for w in [
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
        ] {
            w.corner_radius = CornerRadius::same(8);
        }
        s.visuals.widgets.inactive.weak_bg_fill = if dark {
            Color32::from_rgb(32, 40, 54)
        } else {
            Color32::from_rgb(234, 237, 242)
        };
        s.visuals.widgets.inactive.bg_fill = p.card;
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.line);
        s.visuals.widgets.hovered.weak_bg_fill = if dark {
            Color32::from_rgb(44, 54, 72)
        } else {
            Color32::from_rgb(222, 228, 238)
        };
        s.spacing.item_spacing = vec2(10.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        for (_, f) in s.text_styles.iter_mut() {
            f.size = f.size.max(14.5);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_formats_are_complete_and_safe_for_excel() {
        let f = Found {
            email: "a@b.fr".into(),
            name: "=1+1 \"x\"; y".into(),
            page: "https://b.fr".into(),
            rank: 3,
            phone: "04 91 00 11 22".into(),
            socials: vec!["https://linkedin.com/company/b".into()],
            siret: "812 345 678 00014".into(),
            location: "13001 Marseille".into(),
        };
        let items = [(&f, MxStatus::Valid, true)];
        let t = csv_enriched(&items);
        assert!(t.starts_with('\u{feff}'));
        assert!(t.contains("\"a@b.fr\";\"'=1+1 \"\"x\"\"; y\";\"04 91 00 11 22\";\"13001 Marseille\";\"812 345 678 00014\";\"https://linkedin.com/company/b\";\"MX valide\";\"https://b.fr\";\"Très bien\";\"Oui\""));

        let j = json_enriched(&items);
        assert!(j.contains("\"mx_status\": \"MX valide\"") && j.contains("\"favorite\": true"));

        let txt = txt_plain(&items);
        assert_eq!(txt, "a@b.fr\n");
    }
}
