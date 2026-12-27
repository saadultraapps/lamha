#![cfg_attr(not(test), windows_subsystem = "windows")]
mod app;
mod config;
mod doc;
mod i18n;
mod obj;
mod ops;
mod pdf;
mod platform;
mod render;
mod selftest;
mod text;
mod ui;
mod update;
#[cfg(windows)]
mod win;

use std::sync::Arc;

fn main() {
    #[cfg(windows)]
    win::init_dpi();
    let args: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    if args.len() > 3 && args[1] == "--install-update" { std::process::exit(win::install_update(&args[2], &args[3])); }
    if args.len() > 2 && args[1] == "--selftest" {
        let r = selftest::run(std::path::Path::new(&args[2]), args.get(3).map(std::path::Path::new));
        println!("{:?}", r);
        return;
    }
    let files: Vec<std::path::PathBuf> = args.iter().skip(1).map(std::path::PathBuf::from).filter(|p| p.exists() && app::is_image(p)).collect();
    #[cfg(windows)]
    {
        // a second start hands its files to the running copy and exits
        if args.iter().any(|a| a == "--updated") { win::wait_for_previous(); }
        if win::forward_to_running(&files) { return; }
    }
    let hidden = args.iter().any(|a| a == "--hidden");
    let settings = config::Settings::load();
    i18n::set_lang(&settings.lang);
    // keep the start-with-Windows entry pointing at this copy (and at the new name)
    if settings.start_with_windows { platform::set_autostart(true); }
    let shared = platform::Shared::new(settings);
    for f in &files {
        if let Ok(i) = image::open(f) { shared.push(platform::Incoming { img: i.to_rgba8(), name: f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), path: Some(f.clone()), autosaved: false }); }
    }
    platform::start(shared.clone());
    update::cleanup();
    if args.iter().any(|a| a == "--updated") { shared.toast(i18n::raw("Lamha was updated to version {}").replacen("{}", env!("CARGO_PKG_VERSION"), 1)); }
    // a quiet look for a newer version, a little after starting
    if shared.settings.lock().unwrap().check_updates {
        let s3 = shared.clone();
        std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(8)); update::check(&s3, false); });
    }
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
        let i = i.to_rgba8(); Arc::new(eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() })
    });
    // the same size and place as when it was last closed; started with Windows it stays next to the clock
    let g = config::WinGeom::load();
    let (w, h) = if g.known && g.w >= 400.0 && g.h >= 300.0 { (g.w, g.h) } else { (1280.0, 820.0) };
    let mut vp = eframe::egui::ViewportBuilder::default().with_title(i18n::raw("Lamha")).with_inner_size([w, h]).with_min_inner_size([480.0, 380.0]).with_drag_and_drop(true).with_visible(!hidden);
    if g.known && g.x > -4000.0 && g.y > -4000.0 && g.x < 20000.0 && g.y < 20000.0 { vp = vp.with_position([g.x, g.y]); }
    // a hidden window is maximised when it is first shown (see show_editor)
    if g.known && g.max && !hidden { vp = vp.with_maximized(true); }
    if let Some(i) = icon { vp = vp.with_icon(i); }
    let opts = eframe::NativeOptions { viewport: vp, ..Default::default() };
    let s2 = shared.clone();
    let _ = eframe::run_native("Lamha", opts, Box::new(move |cc| Ok(Box::new(app::LamhaApp::new(cc, s2, hidden)))));
    shared.quit.store(true, std::sync::atomic::Ordering::SeqCst);
    #[cfg(windows)]
    win::shutdown();
}
