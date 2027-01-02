#![cfg_attr(not(test), windows_subsystem = "windows")]
mod app;
mod config;
mod crashlog;
mod doc;
mod i18n;
mod obj;
mod ops;
mod pdf;
mod platform;
mod print;
mod help;
mod pdf_read;
mod view;
mod render;
mod selftest;
mod text;
mod ui;
mod update;
#[cfg(feature = "soft")]
mod soft;
#[cfg(windows)]
mod win;

use std::sync::Arc;

/// %LOCALAPPDATA%\Lamha\lamha.log: what happened at start, so a start that fails can be explained
pub fn log_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    base.join("Lamha").join("lamha.log")
}
pub fn log(line: &str) {
    use std::io::Write;
    let p = log_path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    // keep it small
    if std::fs::metadata(&p).map(|m| m.len() > 256 * 1024).unwrap_or(false) { let _ = std::fs::remove_file(&p); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = write!(f, "{} [{}] {}\r\n", platform::stamp(), std::process::id(), line);
    }
}

/// The two ways to draw the window: OpenGL (glow) and Direct3D 12 (wgpu). The one that worked last is kept.
fn renderer_file() -> std::path::PathBuf { config::config_dir().join("renderer.txt") }

fn native_options(vp: eframe::egui::ViewportBuilder, wgpu: bool) -> eframe::NativeOptions {
    let mut o = eframe::NativeOptions { viewport: vp, ..Default::default() };
    #[cfg(not(feature = "wgpu"))]
    let _ = wgpu;
    #[cfg(feature = "wgpu")]
    if wgpu {
        use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
        let mut setup = WgpuSetupCreateNew::default();
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN | eframe::wgpu::Backends::GL;
        // any graphics card first; with none, Windows' software renderer (WARP) still draws the window
        setup.native_adapter_selector = Some(Arc::new(|adapters, _surface| {
            use eframe::wgpu::DeviceType::*;
            let rank = |a: &eframe::wgpu::Adapter| match a.get_info().device_type { DiscreteGpu => 0, IntegratedGpu => 1, VirtualGpu => 2, Other => 3, Cpu => 4 };
            let best = adapters.iter().min_by_key(|a| rank(a)).cloned().ok_or_else(|| "no graphics adapter".to_string())?;
            log(&format!("drawing with {:?} on {} ({:?})", best.get_info().backend, best.get_info().name, best.get_info().device_type));
            Ok(best)
        }));
        o.renderer = eframe::Renderer::Wgpu;
        o.wgpu_options = WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() };
        return o;
    }
    o.renderer = eframe::Renderer::Glow;
    o
}

fn main() {
    #[cfg(windows)]
    win::init_dpi();
    let args: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    win::log_crashes();
    // a crash is written to the log instead of the program just disappearing
    std::panic::set_hook(Box::new(|info| {
        let loc = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        log(&format!("PANIC in {}: {}{}", std::thread::current().name().unwrap_or("thread"), msg, loc));
        crashlog::add("Program error", &format!("{}{} ({})", msg, loc, std::thread::current().name().unwrap_or("thread")));
    }));
    #[cfg(windows)]
    if args.len() > 3 && args[1] == "--install-update" { std::process::exit(win::install_update(&args[2], &args[3], args.get(4).and_then(|p| p.parse().ok()))); }
    #[cfg(windows)]
    if args.len() > 3 && args[1] == "--remove-old" { std::process::exit(win::remove_old(&args[2], &args[3])); }
    if args.len() > 2 && args[1] == "--selftest" {
        let r = selftest::run(std::path::Path::new(&args[2]), args.get(3).map(std::path::Path::new));
        println!("{:?}", r);
        return;
    }
    log(&format!("start Lamha {} on {}, args {:?}", update::VERSION_LABEL, platform::os_version(), &args[1..]));
    let files: Vec<std::path::PathBuf> = args.iter().skip(1).map(std::path::PathBuf::from).filter(|p| p.exists() && (app::is_image(p) || pdf_read::is_pdf(p))).collect();
    #[cfg(windows)]
    {
        // a second start hands its files to the running copy and exits
        if args.iter().any(|a| a == "--updated" || a.starts_with("--renderer=")) { win::wait_for_previous(); }
        if win::forward_to_running(&files) { log("handed over to the copy that is already running, so this start ends"); return; }
        log("no other copy is running");
    }
    let hidden = args.iter().any(|a| a == "--hidden");
    // the last copy did not close normally: it goes into the table of problems, and the editor says so
    let crashed_before = crashlog::start();
    // undo files left by a copy that did not close normally
    doc::undo_cleanup_old();
    let settings = config::Settings::load();
    i18n::set_lang(&settings.lang);
    // keep the start-with-Windows entry pointing at this copy (and at the new name)
    if settings.start_with_windows { platform::set_autostart(true); }
    let shared = platform::Shared::new(settings);
    // files are opened by the editor itself: it asks which pages of a PDF, and warns about a very large picture
    for f in &files { shared.push(platform::Incoming { img: image::RgbaImage::new(0, 0), name: String::new(), path: Some(f.clone()), autosaved: false }); }
    if crashed_before { shared.toast(i18n::raw("Lamha did not close normally last time. The details were saved in the problem log (Settings > About).").to_string()); }
    log(&format!("settings loaded, start hidden: {}", hidden));
    platform::start(shared.clone());
    #[cfg(windows)]
    { let s3 = shared.clone(); crashlog::start_watch(move || win::editor_hidden(&s3)); }
    log("tray icon and shortcuts ready");
    update::cleanup();
    if args.iter().any(|a| a == "--updated") { shared.toast(i18n::raw("Lamha was updated to version {}").replacen("{}", update::VERSION_LABEL, 1)); }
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
    // which way to draw: named on the command line after a failed try, else the one that worked last, else OpenGL
    let forced = args.iter().find_map(|a| a.strip_prefix("--renderer=")).map(|s| s.to_string());
    let saved = std::fs::read_to_string(renderer_file()).ok().map(|s| s.trim().to_string());
    // OpenGL first; then Direct3D 12 on Windows 10/11, or the processor alone in the Windows 7 build
    let mut order = vec!["glow"];
    if cfg!(feature = "wgpu") { order.push("wgpu"); }
    if cfg!(feature = "soft") { order.push("soft"); }
    let pick = |n: Option<&str>| n.and_then(|n| order.iter().copied().find(|o| *o == n));
    let name = pick(forced.as_deref()).or_else(|| pick(saved.as_deref())).unwrap_or("glow");
    let use_wgpu = name == "wgpu";
    log(&format!("opening the window with {}", name));
    let s2 = shared.clone();
    #[cfg(feature = "soft")]
    let soft_vp = vp.clone();
    let opts = native_options(vp, use_wgpu);
    let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let st2 = started.clone();
    log(&format!("asking Windows for the window ({}x{})", w, h));
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
        #[cfg(feature = "soft")]
        if name == "soft" {
            let r = soft::run(soft_vp, s2.clone(), hidden);
            if r.is_ok() { st2.store(true, std::sync::atomic::Ordering::SeqCst); }
            return r;
        }
        eframe::run_native("Lamha", opts, Box::new(move |cc| {
            st2.store(true, std::sync::atomic::Ordering::SeqCst);
            log(&format!("window made, setting up the editor (OpenGL: {:?})", cc.gl.as_ref().map(|gl| unsafe { use eframe::glow::HasContext; (gl.get_parameter_string(eframe::glow::VERSION), gl.get_parameter_string(eframe::glow::RENDERER)) })));
            let a = app::LamhaApp::new(cc, s2, hidden);
            log("editor ready");
            Ok(Box::new(a))
        })).map_err(|e| e.to_string())
    }));
    let err: Option<String> = match res {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(e),
        Err(p) => Some(p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "crash".into())),
    };
    shared.quit.store(true, std::sync::atomic::Ordering::SeqCst);
    crashlog::clean_exit();
    doc::undo_cleanup_own();
    #[cfg(windows)]
    win::shutdown();
    match err {
        None => {
            if started.load(std::sync::atomic::Ordering::SeqCst) { let _ = std::fs::write(renderer_file(), name); }
            log("closed normally");
        }
        Some(e) => {
            log(&format!("could not open the window with {}: {}", name, e));
            // try the other way once, in a fresh copy (a window system can be set up only once per program)
            // the next way in the list; each fresh copy moves one step on, so this ends
            let next = order.iter().position(|o| *o == name).and_then(|i| order.get(i + 1)).copied();
            if let Some(other) = next {
                log(&format!("starting again with {}", other));
                if let Ok(exe) = std::env::current_exe() {
                    let mut rest: Vec<String> = args.iter().skip(1).filter(|a| *a != "--updated" && !a.starts_with("--renderer=")).cloned().collect();
                    rest.push(format!("--renderer={}", other));
                    if std::process::Command::new(exe).args(rest).spawn().is_ok() { return; }
                }
            }
            let _ = std::fs::remove_file(renderer_file());
            // a graphics card or driver that cannot draw the window gets a plain explanation
            let low = e.to_lowercase();
            let graphics = ["opengl", "glutin", "wgl", "egl", "wgpu", "adapter", "surface", "shader", "context"].iter().any(|k| low.contains(k));
            let head = if graphics { i18n::raw("Lamha could not open because this PC's graphics card or its driver does not support the drawing method it needs (OpenGL 2.1 or newer). Updating the graphics card driver may help.") } else { i18n::raw("Lamha could not open its window.") };
            platform::error_box(&format!("{}\n\n{}\n\n{}\n{}", head, e, i18n::raw("Details are saved in:"), log_path().display()));
        }
    }
}
