#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod extract;
mod icon;
mod intent;
mod mx;
mod sources;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();

    if let Some(dir) = after("--gen-icon") {
        if let Err(e) = icon::write_iconset(std::path::Path::new(&dir)) {
            eprintln!("Erreur génération icône : {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    if let Some(file) = after("--lot") {
        match std::fs::read_to_string(&file) {
            Ok(content) => console(&content, args.iter().any(|a| a == "--approfondie")),
            Err(e) => {
                eprintln!("Impossible de lire {file} : {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }

    if let Some(text) = after("--cherche") {
        console(&text, args.iter().any(|a| a == "--approfondie"));
        return Ok(());
    }

    let shot = after("--screenshot");
    let quiet = shot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MailFinder")
        .with_icon(std::sync::Arc::new(icon::window_icon()))
        .with_inner_size([1220.0, 760.0])
        .with_min_inner_size([860.0, 520.0]);
    if quiet {
        viewport = viewport.with_active(false);
        if cfg!(windows) {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if quiet {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    let ask = after("--demande");
    let sample = args.iter().any(|a| a == "--exemple");
    let force_dark = args.iter().any(|a| a == "--sombre");
    eframe::run_native(
        "MailFinder",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, shot, sample, ask, force_dark)))),
    )
}

/// `--cherche "mots"` or `--lot fichier.txt`: runs the hunt and prints enriched rows in the terminal.
fn console(text: &str, detailed: bool) {
    let (tx, rx) = std::sync::mpsc::channel();
    let mode = if detailed { engine::Mode::Detailed } else { engine::Mode::Fast };
    let clock = std::time::Instant::now();
    engine::start(text.to_string(), mode, Default::default(), tx, || {});
    let (mut sites, mut mails) = (0, std::collections::BTreeMap::<String, engine::Found>::new());
    for e in rx {
        match e {
            engine::Event::Step(s) => eprintln!("[{:>3}s] {s}", clock.elapsed().as_secs()),
            engine::Event::Problem(s) => eprintln!("! {s}"),
            engine::Event::Checked(read) => sites += read as usize,
            engine::Event::Queued => {}
            engine::Event::Mail(f) => match mails.get_mut(&f.email) {
                Some(existing) => existing.merge_from(f),
                None => {
                    mails.insert(f.email.clone(), f);
                }
            },
            engine::Event::Done => break,
        }
    }
    let mut list: Vec<_> = mails.into_values().collect();
    list.sort_by_key(|f| std::cmp::Reverse(f.rank));
    for f in &list {
        println!(
            "{} {:<40} {:<28} {:<15} {:<20} {}",
            f.rank, f.email, f.name, f.phone, f.location, f.page
        );
    }
    eprintln!("{} mails, {sites} sites, {} s", list.len(), clock.elapsed().as_secs());
}
