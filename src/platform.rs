//! Link between the editor and the background part (tray, hotkeys, screen capture).
use crate::config::Settings;
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::atomic::AtomicIsize;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CaptureKind { Region, Full, Window, Scroll, Repeat }

/// a picture for the editor; `autosaved` means `path` is the file this capture was just saved to
pub struct Incoming { pub img: RgbaImage, pub name: String, pub path: Option<PathBuf>, pub autosaved: bool }

pub struct Shared {
    pub queue: Mutex<Vec<Incoming>>,
    pub ctx: OnceLock<eframe::egui::Context>,
    pub settings: Mutex<Settings>,
    pub editor_hwnd: AtomicIsize,
    pub exit_req: std::sync::atomic::AtomicBool,
    pub toasts: Mutex<Vec<String>>,
    pub quit: std::sync::atomic::AtomicBool,
    /// result of registering each shortcut: (name, registered)
    pub hk_status: Mutex<Vec<(String, bool)>>,
    /// the tray menu asked for the settings window
    pub open_settings: std::sync::atomic::AtomicBool,
    /// checking for and installing a new version
    pub update: Mutex<crate::update::UpState>,
    /// a newer version was found and should be shown
    pub update_prompt: std::sync::atomic::AtomicBool,
}
impl Shared {
    pub fn new(s: Settings) -> Arc<Shared> {
        Arc::new(Shared { queue: Mutex::new(Vec::new()), ctx: OnceLock::new(), settings: Mutex::new(s), editor_hwnd: AtomicIsize::new(0), exit_req: Default::default(), toasts: Mutex::new(Vec::new()), quit: Default::default(), hk_status: Mutex::new(Vec::new()), open_settings: Default::default(), update: Mutex::new(crate::update::UpState::Idle), update_prompt: Default::default() })
    }
    pub fn push(&self, inc: Incoming) {
        self.queue.lock().unwrap().push(inc);
        if let Some(c) = self.ctx.get() { c.request_repaint(); }
    }
    pub fn toast(&self, t: String) {
        self.toasts.lock().unwrap().push(t);
        if let Some(c) = self.ctx.get() { c.request_repaint(); }
    }
}

/// The picture on the clipboard: an image, a copied image file, or a path copied as text
pub fn clipboard_image() -> Option<(RgbaImage, Option<PathBuf>)> {
    let mut cb = arboard::Clipboard::new().ok()?;
    if let Ok(img) = cb.get_image() {
        if let Some(mut i) = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()) {
            if i.pixels().all(|p| p[3] == 0) { for p in i.pixels_mut() { p[3] = 255; } }
            return Some((i, None));
        }
    }
    let mut paths: Vec<PathBuf> = cb.get().file_list().unwrap_or_default();
    if paths.is_empty() { if let Ok(t) = cb.get_text() { let p = PathBuf::from(t.trim().trim_matches('"')); if p.exists() { paths.push(p); } } }
    for p in paths { if crate::app::is_image(&p) { if let Ok(i) = image::open(&p) { return Some((i.to_rgba8(), Some(p))); } } }
    None
}
/// Open the clipboard picture as a new image in the editor; false when there is none
pub fn open_clipboard(sh: &Shared) -> bool {
    match clipboard_image() {
        Some((img, path)) => {
            let name = path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| format!("Clipboard_{}", stamp()));
            sh.push(Incoming { img, name, path, autosaved: false });
            true
        }
        None => false,
    }
}
/// Save a new capture to the save folder (used when automatic saving is on, or by the Save button)
pub fn save_capture(sh: &Shared, img: &RgbaImage, name: &str) -> Result<PathBuf, String> {
    let s = sh.settings.lock().unwrap().clone();
    let p = crate::app::unique_path(std::path::Path::new(&s.save_dir), name, &s.format);
    crate::app::save_image(img, &p, &s.export())?;
    crate::config::recent_add(&p);
    Ok(p)
}
pub fn stamp() -> String {
    // local time is not available without extra crates on every platform; use a sortable UTC-based stamp
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, mo, d, h, mi, s) = civil(secs as i64 + local_offset_secs());
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", y, mo, d, h, mi, s)
}
fn civil(t: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = t.div_euclid(86400); let rem = t.rem_euclid(86400);
    let z = days + 719468; let era = z.div_euclid(146097); let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d, (rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32)
}

#[cfg(windows)]
pub use crate::win::{printers, print_pages, printer_settings_window, error_box, os_version, process_running, low_priority, editor_hidden, open_url, http_get, swap_and_restart, update_balloon, hide_editor, local_offset_secs, open_file, request_capture, reveal_file, set_autostart, start, suspend_hotkeys, update_hotkeys};

#[cfg(not(windows))]
mod other {
    use super::*;
    pub fn start(_s: Arc<Shared>) {}
    pub fn request_capture(shared: &Arc<Shared>, kind: CaptureKind, _delay: u32) {
        // capture only exists on Windows; for testing on Linux load an image named by LAKTA_TEST_CAPTURE
        if let Ok(p) = std::env::var("LAKTA_TEST_CAPTURE") {
            if let Ok(img) = image::open(&p) {
                let img = img.to_rgba8(); let name = crate::config::capture_name(&shared.settings.lock().unwrap().name_prefix);
                let auto = shared.settings.lock().unwrap().auto_save;
                let path = if auto { save_capture(shared, &img, &name).ok() } else { None };
                if let Some(p) = &path { shared.toast(format!("{}: {}", crate::i18n::raw("Saved"), p.display())); }
                let _ = kind;
                shared.push(Incoming { img, name: path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or(name), autosaved: path.is_some(), path });
                return;
            }
        }
        shared.toast("Screen capture works on Windows only".into());
    }
    pub fn update_hotkeys() {}
    /// Linux, for testing only: curl does the download
    pub fn http_get(url: &str, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>, String> {
        let out = std::process::Command::new("curl").args(["-sSfL", "-A", "Lamha", url]).output().map_err(|e| e.to_string())?;
        if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()); }
        progress(out.stdout.len() as u64, out.stdout.len() as u64);
        Ok(out.stdout)
    }
    pub fn swap_and_restart(_exe: &std::path::Path, _new: &std::path::Path, _v: &str) -> Result<(), String> { Err("Updating works on Windows only".into()) }
    pub fn update_balloon(_v: &str) {}
    pub fn printers() -> (Vec<String>, Option<String>) { (vec!["Test printer".into()], None) }
    pub fn print_pages(_n: &str, _s: &crate::print::PrintSettings, _d: Option<&[u8]>, _p: &[Vec<crate::print::Placed>], _i: &[(Vec<u8>, u32, u32, String)], _t: &str) -> Result<(), String> { Err("Printing works on Windows only".into()) }
    pub fn printer_settings_window(_sh: &Shared, _n: &str, _s: &crate::print::PrintSettings, _p: Option<&[u8]>) -> Option<(Vec<u8>, bool, i16, u32)> { None }
    pub fn error_box(t: &str) { eprintln!("{}", t); }
    pub fn os_version() -> String { std::env::consts::OS.into() }
    pub fn low_priority() {}
    pub fn editor_hidden(_s: &Shared) -> bool { false }
    pub fn process_running(pid: u32) -> bool { pid != 0 && std::fs::read_to_string(format!("/proc/{}/stat", pid)).map(|s| !s.contains(") Z ")).unwrap_or(false) }
    pub fn open_url(u: &str) { let _ = std::process::Command::new("xdg-open").arg(u).spawn(); }
    pub fn hide_editor(_s: &Shared) {}
    pub fn show_editor(_s: &Shared) {}
    pub fn notify(_t: &str) {}
    pub fn set_autostart(_on: bool) {}
    pub fn local_offset_secs() -> i64 { 0 }
    pub fn suspend_hotkeys(_on: bool) {}
    pub fn open_file(p: &std::path::Path) { let _ = std::process::Command::new("xdg-open").arg(p).spawn(); }
    pub fn reveal_file(p: &std::path::Path) { if let Some(d) = p.parent() { let _ = std::process::Command::new("xdg-open").arg(d).spawn(); } }
}
#[cfg(not(windows))]
pub use other::*;
