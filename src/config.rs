//! Settings saved as JSON in the user's app data folder.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum AfterCapture { Edit, Save, Copy, SaveAndCopy }

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub hk_region: String,
    pub hk_full: String,
    pub hk_window: String,
    pub hk_scroll: String,
    pub hk_repeat: String,
    /// open the clipboard picture in the editor
    pub hk_paste: String,
    pub use_print_screen: bool,
    pub after_capture: AfterCapture,
    pub save_dir: String,
    pub format: String,
    pub jpg_quality: u8,
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    pub scroll_delay_ms: u32,
    pub scroll_notches: u32,
    pub scroll_max_frames: u32,
    /// the person scrolls and the app follows
    pub scroll_manual: bool,
    /// "en" or "ar"
    pub lang: String,
    /// "system", "light" or "dark"
    pub theme: String,
    /// what Print Screen does: "region", "full", "window", "scroll" or "none"
    pub prtsc: String,
    pub ask_after_save: bool,
    /// save every capture to the folder as soon as it is taken
    pub auto_save: bool,
    /// tool bar: 0 one column, 1 two columns, 2 a bar at the top, 3 top and side
    pub tb_layout: u8,
    pub tb_icon: u32,
    /// tools the person hid, by name
    pub tb_hidden: Vec<String>,
    /// with layout 3, the tools that go in the top bar
    pub tb_top: Vec<String>,
    /// after a capture: show the buttons, then (or straight away) open, save and/or copy
    pub cap_bar: bool,
    pub after_edit: bool,
    pub after_save: bool,
    pub after_copy: bool,
    pub after_v2: bool,
    /// right mouse button on the picture: 0 menu of tools, 1 back to Select, 2 nothing
    pub rb_click: u8,
    /// tool chosen by a double right-click ("" for nothing)
    pub rb_double: String,
    /// look on GitHub for a newer version when the app starts
    pub check_updates: bool,
    /// start of the name of each saved capture
    pub name_prefix: String,
    /// the defaults of 2.9.0 (folder Lamha_shots, names SSLamha) were applied
    pub shots_v3: bool,
    /// a version the person chose to skip
    pub skip_version: String,
    /// smaller files: PDF pages as JPEG at this quality (0 = lossless), pictures no longer than this on their long side (0 = as they are),
    /// and PNG packed as tightly as possible
    pub pdf_quality: u8,
    pub max_side: u32,
    pub png_small: bool,
}
impl Settings {
    pub fn export(&self) -> Export { Export { jpg_q: self.jpg_quality, pdf_q: self.pdf_quality, max_side: self.max_side, png_small: self.png_small } }
}
/// How saved files are made smaller
#[derive(Clone, Copy, Debug)]
pub struct Export { pub jpg_q: u8, pub pdf_q: u8, pub max_side: u32, pub png_small: bool }
impl Export {
    /// the picture itself, or a smaller copy when it is longer than max_side
    pub fn fit<'a>(&self, img: &'a image::RgbaImage) -> std::borrow::Cow<'a, image::RgbaImage> {
        let (w, h) = img.dimensions();
        let m = w.max(h);
        if self.max_side == 0 || m <= self.max_side { return std::borrow::Cow::Borrowed(img); }
        let k = self.max_side as f32 / m as f32;
        std::borrow::Cow::Owned(image::imageops::resize(img, ((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1), image::imageops::FilterType::Lanczos3))
    }
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            hk_region: "Ctrl+Shift+1".into(), hk_full: "Ctrl+Shift+2".into(), hk_window: "Ctrl+Shift+3".into(),
            hk_scroll: "Ctrl+Shift+4".into(), hk_repeat: "Ctrl+Shift+5".into(), hk_paste: "Ctrl+Shift+6".into(), use_print_screen: true,
            after_capture: AfterCapture::Edit, save_dir: default_save_dir().to_string_lossy().into(), format: "png".into(),
            jpg_quality: 92, close_to_tray: true, start_with_windows: false, scroll_delay_ms: 600, scroll_notches: 4, scroll_max_frames: 80, scroll_manual: false,
            lang: default_lang(), theme: "system".into(), prtsc: "region".into(), ask_after_save: true, auto_save: false, tb_layout: 0, tb_icon: 22, tb_hidden: Vec::new(), tb_top: ["Crop", "Perspective", "Rotate", "Canvas", "Eyedrop", "RemoveColors"].iter().map(|s| s.to_string()).collect(), cap_bar: true, after_edit: true, after_save: false, after_copy: false, after_v2: false, rb_click: 0, rb_double: "Select".into(), check_updates: true, name_prefix: "SSLamha".into(), shots_v3: false, skip_version: String::new(), pdf_quality: 0, max_side: 0, png_small: false,
        }
    }
}
pub fn config_dir() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".config")).unwrap_or_else(|_| PathBuf::from(".")));
    let dir = base.join("Lamha");
    // the app was called Lakta before: bring its settings and history along once
    if !dir.exists() {
        let old = base.join("Lakta");
        if old.is_dir() && std::fs::create_dir_all(&dir).is_ok() {
            if let Ok(rd) = std::fs::read_dir(&old) { for e in rd.flatten() { if e.path().is_file() { let _ = std::fs::copy(e.path(), dir.join(e.file_name())); } } }
        }
    }
    dir
}
/// Lamha_shots in the Windows Pictures folder, wherever it is (moved, or in OneDrive)
pub fn default_save_dir() -> PathBuf { pictures_dir().join("Lamha_shots") }
pub fn pictures_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = crate::win::known_pictures() { return p; }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Pictures")
}
/// Start of a capture's file name, then the date and time
pub fn capture_name(prefix: &str) -> String {
    let p = prefix.trim().trim_end_matches('_');
    let p: String = p.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c)).collect();
    format!("{}_{}", if p.is_empty() { "SSLamha" } else { &p }, crate::platform::stamp())
}
impl Settings {
    pub fn load() -> Settings {
        let mut s: Settings = std::fs::read_to_string(config_dir().join("settings-v2.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if !s.after_v2 {
            // the older single choice becomes the new ticks
            s.after_edit = s.after_capture == AfterCapture::Edit;
            s.after_save = matches!(s.after_capture, AfterCapture::Save | AfterCapture::SaveAndCopy);
            s.after_copy = matches!(s.after_capture, AfterCapture::Copy | AfterCapture::SaveAndCopy);
            s.after_v2 = true;
        }
        if !s.shots_v3 {
            // the folder and names change only for people who still had the old ones
            let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
            let (pics, pics2) = (PathBuf::from(home).join("Pictures"), pictures_dir());
            let cur = PathBuf::from(&s.save_dir);
            let old = [pics.join("Lamha"), pics.join("Lakta"), pics2.join("Lamha"), pics2.join("Lakta")];
            if s.save_dir.trim().is_empty() || old.contains(&cur) { s.save_dir = default_save_dir().to_string_lossy().into(); }
            if s.name_prefix.trim().is_empty() || s.name_prefix == "Screenshot" { s.name_prefix = "SSLamha".into(); }
            s.shots_v3 = true;
        }
        s
    }
    pub fn save(&self) {
        let d = config_dir(); let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(self) { let _ = std::fs::write(d.join("settings-v2.json"), s); }
    }
}

/// Where and how big the window was when it was last closed
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct WinGeom { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub max: bool, pub known: bool }
impl WinGeom {
    pub fn load() -> WinGeom { std::fs::read_to_string(config_dir().join("window.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }
    pub fn save(&self) { let d = config_dir(); let _ = std::fs::create_dir_all(&d); if let Ok(s) = serde_json::to_string(self) { let _ = std::fs::write(d.join("window.json"), s); } }
}

/// Arabic unless chosen otherwise in the settings
fn default_lang() -> String { "en".into() }

// ------------------------------------------------------------------ recently saved files (last 10)
static RECENT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn recent_file() -> PathBuf { config_dir().join("recent.json") }
fn recent_read() -> Vec<PathBuf> {
    std::fs::read_to_string(recent_file()).ok().and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default().into_iter().map(PathBuf::from).collect()
}
fn recent_write(v: &[PathBuf]) {
    let _ = std::fs::create_dir_all(config_dir());
    let list: Vec<String> = v.iter().map(|p| p.to_string_lossy().to_string()).collect();
    if let Ok(s) = serde_json::to_string_pretty(&list) { let _ = std::fs::write(recent_file(), s); }
}
pub fn recent_list() -> Vec<PathBuf> { let _g = RECENT_LOCK.lock().unwrap(); recent_read() }
pub fn recent_add(p: &std::path::Path) {
    let _g = RECENT_LOCK.lock().unwrap();
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut v = recent_read();
    v.retain(|x| *x != p);
    v.insert(0, p);
    v.truncate(10);
    recent_write(&v);
}
pub fn recent_remove(p: &std::path::Path) { let _g = RECENT_LOCK.lock().unwrap(); let mut v = recent_read(); v.retain(|x| x != p); recent_write(&v); }
pub fn recent_clear() { let _g = RECENT_LOCK.lock().unwrap(); recent_write(&[]); }
