#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod extract;
mod intent;
mod sources;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if let Some(text) = after("--cherche") {
        console(&text, args.iter().any(|a| a == "--approfondie"));
        return Ok(());
    }
    let shot = after("--screenshot");
    let quiet = shot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MailFinder")
        .with_inner_size([1080.0, 720.0])
        .with_min_inner_size([720.0, 480.0]);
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
    // Opens the window with a search already running.
    let ask = after("--demande");
    let sample = args.iter().any(|a| a == "--exemple");
    eframe::run_native("MailFinder", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, shot, sample, ask)))))
}

/// `--cherche "mots"`: same search, results in the terminal.
fn console(text: &str, detailed: bool) {
    let (tx, rx) = std::sync::mpsc::channel();
    let mode = if detailed { engine::Mode::Detailed } else { engine::Mode::Fast };
    let clock = std::time::Instant::now();
    engine::start(text.to_string(), mode, Default::default(), tx, || {});
    let (mut sites, mut mails) = (0, std::collections::BTreeMap::new());
    for e in rx {
        match e {
            engine::Event::Step(s) => eprintln!("[{:>3}s] {s}", clock.elapsed().as_secs()),
            engine::Event::Problem(s) => eprintln!("! {s}"),
            engine::Event::Checked(read) => sites += read as usize,
            engine::Event::Queued => {}
            engine::Event::Mail(f) => {
                let r = mails.entry(f.email.clone()).or_insert(f.clone());
                if f.rank > r.rank {
                    *r = f;
                }
            }
            engine::Event::Done => break,
        }
    }
    let mut list: Vec<_> = mails.into_values().collect();
    list.sort_by_key(|f| std::cmp::Reverse(f.rank));
    for f in &list {
        println!("{} {:<45} {:<35} {}", f.rank, f.email, f.name, f.page);
    }
    eprintln!("{} mails, {sites} sites, {} s", list.len(), clock.elapsed().as_secs());
}
