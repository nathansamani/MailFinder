//! The window: one search bar, one list, one export.
use crate::engine::{self, Event, Found, Mode};
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, RichText, Sense, Stroke, vec2};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(24, 32, 46);
const SOFT: Color32 = Color32::from_rgb(98, 108, 124);
const LINE: Color32 = Color32::from_rgb(222, 226, 232);
const PAPER: Color32 = Color32::from_rgb(246, 247, 249);
const BLUE: Color32 = Color32::from_rgb(28, 92, 200);
const BLUE_SOFT: Color32 = Color32::from_rgb(229, 238, 252);
const GREEN: Color32 = Color32::from_rgb(22, 128, 80);
const AMBER: Color32 = Color32::from_rgb(176, 112, 10);
const RED: Color32 = Color32::from_rgb(190, 48, 48);

const EXAMPLES: [&str; 4] =
    ["agence de tournage marseille", "photographe mariage lyon", "traiteur bordeaux", "fleuriste nantes"];
const HISTORY: usize = 20;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Past {
    query: String,
    mails: Vec<Found>,
}

struct Run {
    rx: Receiver<Event>,
    stop: Arc<AtomicBool>,
    began: Instant,
}

pub struct App {
    input: String,
    /// What the list on screen answers.
    shown: Option<String>,
    mode: Mode,
    run: Option<Run>,
    mails: Vec<Found>,
    index: HashMap<String, usize>,
    step: String,
    problem: Option<String>,
    queued: usize,
    checked: usize,
    sites: usize,
    took: Duration,
    filter: String,
    show_doubtful: bool,
    note: Option<(String, Instant)>,
    past: Vec<Past>,
    focus_bar: bool,
    quiet: bool,
    shot: Option<String>,
    frames: u32,
}

fn store() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("MailFinder").join("recherches.json"))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<String>, sample: bool, ask: Option<String>) -> Self {
        style(&cc.egui_ctx);
        let quiet = shot.is_some();
        // A check never shows or touches the person's own searches.
        let past = if quiet { Vec::new() } else { store().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() };
        let mut app = Self {
            input: String::new(),
            shown: None,
            mode: Mode::Fast,
            run: None,
            mails: Vec::new(),
            index: HashMap::new(),
            step: String::new(),
            problem: None,
            queued: 0,
            checked: 0,
            sites: 0,
            took: Duration::ZERO,
            filter: String::new(),
            show_doubtful: false,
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
            app.launch(&cc.egui_ctx);
        }
        app
    }

    /// Made-up rows, to look at the list without searching.
    fn sample(&mut self) {
        self.input = EXAMPLES[0].into();
        self.shown = Some(self.input.clone());
        for (i, n) in ["Studio Exemple", "Films du Port", "Calanque Images", "Atelier Mistral", "Plan Large"].iter().enumerate() {
            let host = n.to_lowercase().replace(' ', "-");
            for (k, who) in ["contact", "production", "casting"].iter().enumerate() {
                let rank = 3 - ((i + k) % 3) as u8;
                self.add(Found { email: format!("{who}@{host}.example"), name: n.to_string(), page: format!("https://{host}.example/contact"), rank });
            }
        }
        (self.queued, self.checked, self.sites, self.took) = (300, 300, 72, Duration::from_secs(94));
    }

    fn add(&mut self, f: Found) {
        match self.index.get(&f.email) {
            Some(&i) if f.rank > self.mails[i].rank => self.mails[i] = f,
            Some(_) => {}
            None => {
                self.index.insert(f.email.clone(), self.mails.len());
                self.mails.push(f);
            }
        }
    }

    fn clear(&mut self) {
        self.mails.clear();
        self.index.clear();
        self.filter.clear();
        self.problem = None;
        self.show_doubtful = false;
        (self.queued, self.checked, self.sites, self.took) = (0, 0, 0, Duration::ZERO);
    }

    fn launch(&mut self, ctx: &egui::Context) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.run.is_some() {
            return;
        }
        self.clear();
        self.step = "Démarrage".into();
        self.shown = Some(text.clone());
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = ctx.clone();
        engine::start(text, self.mode, stop.clone(), tx, move || ctx.request_repaint_after(Duration::from_millis(100)));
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
        ctx.request_repaint_after(Duration::from_millis(500));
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

    fn visible(&self) -> Vec<usize> {
        let f = crate::intent::fold(self.filter.trim());
        let mut v: Vec<usize> = (0..self.mails.len())
            .filter(|&i| {
                let m = &self.mails[i];
                (self.show_doubtful || m.rank > 1)
                    && (f.is_empty() || crate::intent::fold(&format!("{} {} {}", m.email, m.name, m.page)).contains(&f))
            })
            .collect();
        v.sort_by(|&a, &b| {
            let (a, b) = (&self.mails[a], &self.mails[b]);
            b.rank.cmp(&a.rank).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.email.cmp(&b.email))
        });
        v
    }

    fn export(&mut self, rows: &[usize]) {
        let label: String = self.shown.clone().unwrap_or_default().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Enregistrer la liste")
            .set_file_name(format!("mails-{}.csv", label.trim_matches('-')))
            .add_filter("Tableau (Excel, Numbers)", &["csv"])
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, csv(rows.iter().map(|&i| &self.mails[i]))) {
            Ok(()) => self.say(format!("{} enregistrés.", count(rows.len()))),
            Err(e) => self.say(format!("Le fichier n'a pas pu être enregistré : {e}")),
        }
    }

    // -------------------------------------------------------------- drawing

    fn bar(&mut self, ui: &mut egui::Ui, width: f32) {
        let running = self.run.is_some();
        let (mut go, mut halt) = (false, false);
        ui.allocate_ui_with_layout(vec2(width, 50.0), Layout::left_to_right(Align::Center), |ui| {
            let button = 130.0;
            Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.5, BLUE)).corner_radius(10).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
                let r = ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.input)
                        .desired_width(width - button - 42.0)
                        .font(FontId::proportional(18.0))
                        .text_color(INK)
                        .frame(Frame::NONE)
                        .hint_text(RichText::new("Un métier et une ville, ou l'adresse d'un site").color(SOFT)),
                );
                if self.focus_bar {
                    r.request_focus();
                    self.focus_bar = false;
                }
                go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
            let (text, fill) = if running { ("Arrêter", RED) } else { ("Trouver", BLUE) };
            let can = running || !self.input.trim().is_empty();
            let b = egui::Button::new(RichText::new(text).size(17.0).strong().color(Color32::WHITE)).fill(fill).stroke(Stroke::NONE).corner_radius(10).min_size(vec2(button, 48.0));
            if ui.add_enabled(can, b).clicked() {
                match &self.run {
                    Some(r) => {
                        // The readers finish on their own; the list is usable at once.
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
            self.launch(&ui.ctx().clone());
        }
    }

    fn modes(&mut self, ui: &mut egui::Ui) {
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
                let b = egui::Button::new(RichText::new(name).size(14.0).color(if on { BLUE } else { SOFT }))
                    .fill(if on { BLUE_SOFT } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(1.0, if on { BLUE } else { LINE }))
                    .corner_radius(8)
                    .min_size(vec2(0.0, 30.0));
                if ui.add(b).on_hover_text(hint).clicked() {
                    self.mode = m;
                }
            }
        });
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width().min(720.0);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.2).max(24.0));
            ui.label(RichText::new("Quels mails cherchez-vous ?").size(32.0).strong().color(INK));
            ui.add_space(6.0);
            ui.label(RichText::new("Écrivez comme vous parlez. Les adresses publiques arrivent dans une liste.").size(16.0).color(SOFT));
            ui.add_space(22.0);
            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                self.bar(ui, width);
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(vec2(width, 32.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new("Recherche").color(SOFT));
                    self.modes(ui);
                });
                ui.add_space(26.0);
                ui.label(RichText::new("Essayez par exemple").color(SOFT));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for e in EXAMPLES {
                        if ui.add(chip(e)).clicked() {
                            self.input = e.into();
                            self.focus_bar = true;
                        }
                    }
                });
                if !self.past.is_empty() {
                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Vos recherches").color(SOFT));
                        if ui.button(RichText::new("Tout effacer").color(SOFT)).clicked() {
                            self.past.clear();
                            self.write_past();
                        }
                    });
                    ui.add_space(4.0);
                    let mut open = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, p) in self.past.iter().enumerate().take(8) {
                            let n = p.mails.iter().filter(|m| m.rank > 1).count();
                            if ui.add(chip(&format!("{}  ({n})", p.query))).clicked() {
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
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let back = egui::Button::new(RichText::new("Accueil").size(15.0).color(INK)).corner_radius(8).min_size(vec2(84.0, 48.0));
            if ui.add_enabled(self.run.is_none(), back).clicked() {
                self.shown = None;
                self.focus_bar = true;
            }
            self.bar(ui, width - 94.0);
        });
        ui.add_space(10.0);

        let rows = self.visible();
        let doubtful = self.mails.iter().filter(|m| m.rank == 1).count();
        let good = self.mails.len() - doubtful;
        ui.horizontal(|ui| {
            ui.label(RichText::new(count(good)).size(22.0).strong().color(INK));
            ui.add_space(6.0);
            let t = self.took.as_secs();
            let sites = if self.sites > 1 { format!("{} sites lus", self.sites) } else { format!("{} site lu", self.sites) };
            if self.run.is_some() {
                ui.add(egui::Spinner::new().size(16.0).color(BLUE));
                ui.label(RichText::new(format!("{}  ·  {}  ·  {}:{:02}", self.step, sites, t / 60, t % 60)).color(SOFT));
            } else if self.sites > 0 {
                ui.label(RichText::new(format!("{sites} en {}:{:02}", t / 60, t % 60)).color(SOFT));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.modes(ui));
        });
        if self.run.is_some() {
            let done = if self.queued == 0 { 0.0 } else { self.checked as f32 / self.queued as f32 };
            ui.add(egui::ProgressBar::new(done).desired_height(5.0).fill(BLUE).corner_radius(3));
        }
        ui.add_space(6.0);
        if let Some(p) = &self.problem {
            ui.label(RichText::new(p).color(RED));
        }

        ui.horizontal(|ui| {
            Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, LINE)).corner_radius(8).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .desired_width(220.0)
                        .frame(Frame::NONE)
                        .hint_text("Filtrer la liste"),
                );
            });
            if doubtful > 0 {
                ui.checkbox(&mut self.show_doubtful, RichText::new(format!("Montrer aussi {doubtful} à vérifier")).color(SOFT));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let some = !rows.is_empty();
                let save = egui::Button::new(RichText::new("Exporter vers Excel").color(Color32::WHITE).strong()).fill(GREEN).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(160.0, 34.0));
                if ui.add_enabled(some, save).clicked() {
                    self.export(&rows);
                }
                let copy = egui::Button::new(RichText::new("Copier les mails").color(INK)).corner_radius(8).min_size(vec2(130.0, 34.0));
                if ui.add_enabled(some, copy).on_hover_text("Un mail par ligne, prêt à coller").clicked() {
                    let all: Vec<&str> = rows.iter().map(|&i| self.mails[i].email.as_str()).collect();
                    ui.ctx().copy_text(all.join("\n"));
                    self.say(format!("{} copiés.", count(rows.len())));
                }
            });
        });
        ui.add_space(8.0);

        if rows.is_empty() {
            let text = if self.run.is_some() {
                "Les premiers mails arrivent en général au bout de quelques secondes."
            } else if !self.filter.is_empty() {
                "Aucun mail ne correspond à ce filtre."
            } else if doubtful > 0 {
                "Rien de sûr pour cette recherche. Cochez la case ci-dessus pour voir les mails à vérifier."
            } else {
                "Aucun mail trouvé. Essayez un métier plus courant, une ville plus grande, ou la recherche approfondie."
            };
            ui.add_space(60.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(text).size(16.0).color(SOFT)));
            return;
        }
        Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, LINE)).corner_radius(10).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| self.table(ui, &rows));
    }

    fn table(&mut self, ui: &mut egui::Ui, rows: &[usize]) {
        let mut remove = None;
        let mut copied = None;
        let w = ui.available_width();
        TableBuilder::new(ui)
            .striped(false)
            .auto_shrink([false, false])
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(w * 0.33).clip(true))
            .column(Column::exact(w * 0.23).clip(true))
            .column(Column::remainder().clip(true))
            .column(Column::exact(116.0))
            .column(Column::exact(64.0))
            .header(30.0, |mut h| {
                for t in ["Mail", "Entreprise", "Trouvé sur", "Correspond", ""] {
                    h.col(|ui| {
                        ui.label(RichText::new(t).size(13.0).color(SOFT));
                    });
                }
            })
            .body(|body| {
                body.rows(34.0, rows.len(), |mut row| {
                    let i = rows[row.index()];
                    let m = &self.mails[i];
                    row.col(|ui| {
                        let l = egui::Label::new(RichText::new(&m.email).size(15.0).color(INK)).truncate().sense(Sense::click());
                        if ui.add(l).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Cliquer pour copier").clicked() {
                            copied = Some(m.email.clone());
                        }
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&m.name).color(INK)).truncate());
                    });
                    row.col(|ui| {
                        let short = m.page.split("://").nth(1).unwrap_or(&m.page).trim_start_matches("www.").trim_end_matches('/');
                        let l = egui::Label::new(RichText::new(short).color(BLUE)).truncate().sense(Sense::click());
                        if ui.add(l).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Ouvrir la page").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&m.page));
                        }
                    });
                    row.col(|ui| {
                        let (t, c) = match m.rank {
                            3 => ("Très bien", GREEN),
                            2 => ("Bien", BLUE),
                            _ => ("À vérifier", AMBER),
                        };
                        ui.label(RichText::new(t).size(14.0).color(c));
                    });
                    row.col(|ui| {
                        if ui.add(egui::Button::new(RichText::new("Retirer").size(13.0).color(SOFT)).frame(false)).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            });
        if let Some(mail) = copied {
            ui.ctx().copy_text(mail.clone());
            self.say(format!("{mail} copié."));
        }
        if let Some(i) = remove {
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
        // With a search asked on the command line, the picture waits for its results.
        if self.frames >= 120 && self.run.is_none() {
            self.shot = None;
            ctx.request_screenshot(move |im| {
                let bytes: Vec<u8> = im.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Some(dir) = std::path::Path::new(&path).parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let saved = image::save_buffer(&path, &bytes, im.resolution()[0] as u32, im.resolution()[1] as u32, image::ColorType::Rgba8);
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
        self.listen(&ctx);
        egui::Panel::bottom("bas").show_separator_line(false).frame(Frame::new().fill(PAPER).inner_margin(Margin::symmetric(24, 10))).show(ui, |ui| {
            ui.label(
                RichText::new("Adresses publiées par les entreprises elles-mêmes. Si vous leur écrivez : dites qui vous êtes et proposez toujours de se désinscrire.")
                    .size(12.5)
                    .color(SOFT),
            );
        });
        egui::CentralPanel::default().frame(Frame::new().fill(PAPER).inner_margin(Margin { left: 24, right: 24, top: 18, bottom: 4 })).show(ui, |ui| {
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
                egui::Area::new(egui::Id::unique("note")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -48.0)).show(&ctx, |ui| {
                    Frame::new().fill(INK).corner_radius(8).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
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
        // Closing mid-search keeps what was already found.
        if let Some(r) = self.run.take() {
            r.stop.store(true, Ordering::Relaxed);
            for e in r.rx.try_iter() {
                if let Event::Mail(f) = e {
                    self.add(f);
                }
            }
            self.remember();
        }
    }
}

fn count(n: usize) -> String {
    format!("{n} mail{}", if n > 1 { "s" } else { "" })
}

fn chip(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).size(14.0).color(INK))
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(8)
        .min_size(vec2(0.0, 32.0))
}

/// Semicolons and a byte-order mark: opens directly in a French Excel, accents intact.
fn csv<'a>(rows: impl Iterator<Item = &'a Found>) -> String {
    let cell = |s: &str| {
        // A leading sign would make Excel run the text as a formula.
        let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
        format!("\"{}\"", s.replace('"', "\"\""))
    };
    let mut out = String::from("\u{feff}Mail;Entreprise;Page;Correspondance\r\n");
    for m in rows {
        let rank = ["", "À vérifier", "Bien", "Très bien"][m.rank.min(3) as usize];
        out.push_str(&[cell(&m.email), cell(&m.name), cell(&m.page), cell(rank)].join(";"));
        out.push_str("\r\n");
    }
    out
}

fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::light();
        s.visuals.panel_fill = PAPER;
        s.visuals.override_text_color = None;
        s.visuals.selection.bg_fill = Color32::from_rgb(190, 214, 250);
        s.visuals.selection.stroke = Stroke::new(1.0, INK);
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
            w.corner_radius = CornerRadius::same(8);
        }
        s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(234, 237, 242);
        s.visuals.widgets.inactive.bg_fill = Color32::WHITE;
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(176, 184, 196));
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(222, 228, 238);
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
    fn export_is_safe_for_excel() {
        let f = Found { email: "a@b.fr".into(), name: "=1+1 \"x\"; y".into(), page: "https://b.fr".into(), rank: 3 };
        let t = csv([f].iter());
        assert!(t.starts_with('\u{feff}'));
        assert!(t.contains("\"a@b.fr\";\"'=1+1 \"\"x\"\"; y\";\"https://b.fr\";\"Très bien\""));
    }
}
