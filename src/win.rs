//! Windows side: tray icon, global hotkeys, screen capture with a selection overlay, scrolling capture.
#![allow(non_snake_case, clippy::missing_safety_doc)]
use crate::platform::{CaptureKind, Incoming, Shared};
use image::RgbaImage;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetModuleHandleExW, GetModuleFileNameW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::SystemInformation::GetSystemTime;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows_sys::Win32::System::Time::SystemTimeToFileTime;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
static AGENT: AtomicIsize = AtomicIsize::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static LAST_REGION: Mutex<Option<RECT>> = Mutex::new(None);
static LAST_SAVED: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
/// the last balloon offered a new version
static UPDATE_BALLOON: AtomicBool = AtomicBool::new(false);
static SCROLL_STOP: AtomicBool = AtomicBool::new(false);

const AGENT_CLASS: &str = "LamhaAgentWindow";
const WM_APP_CAPTURE: u32 = WM_APP + 1;
const WM_APP_HOTKEYS: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
const WM_APP_QUIT: u32 = WM_APP + 4;
const WM_APP_NOTIFY: u32 = WM_APP + 5;
const WM_APP_SUSPEND: u32 = WM_APP + 6;
fn tx(s: &'static str) -> &'static str { crate::i18n::raw(s) }

fn wz(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
fn hinst() -> HINSTANCE { unsafe { GetModuleHandleW(std::ptr::null()) } }
fn editor(sh: &Shared) -> HWND { sh.editor_hwnd.load(Ordering::SeqCst) as HWND }
fn agent() -> HWND { AGENT.load(Ordering::SeqCst) as HWND }

/// Must run before any window exists so all coordinates are real pixels
/// A Windows function that older Windows (7, 8) does not have: looked up when needed instead of required at start
unsafe fn user32_fn(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    let m = wz("user32.dll");
    let h = windows_sys::Win32::System::LibraryLoader::LoadLibraryW(m.as_ptr());
    if h.is_null() { return None; }
    windows_sys::Win32::System::LibraryLoader::GetProcAddress(h, name.as_ptr())
}
pub fn init_dpi() {
    unsafe {
        // Windows 10: sharp at every screen scale; Windows 7/8: the older, whole-system way
        if let Some(f) = user32_fn(b"SetProcessDpiAwarenessContext\0") {
            let f: unsafe extern "system" fn(DPI_AWARENESS_CONTEXT) -> BOOL = std::mem::transmute(f);
            f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        } else { SetProcessDPIAware(); }
    }
}
unsafe fn dpi_for_window(h: HWND) -> u32 {
    match user32_fn(b"GetDpiForWindow\0") {
        Some(f) => { let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(f); f(h) }
        None => 96,
    }
}

// ------------------------------------------------------------------ single instance
pub fn forward_to_running(files: &[std::path::PathBuf]) -> bool {
    unsafe {
        let cls = wz(AGENT_CLASS);
        let h = FindWindowW(cls.as_ptr(), std::ptr::null());
        if h.is_null() { return false; }
        let joined: String = files.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>().join("\n");
        let data: Vec<u16> = joined.encode_utf16().collect();
        let cds = COPYDATASTRUCT { dwData: 0x4C414B54, cbData: (data.len() * 2) as u32, lpData: data.as_ptr() as *mut c_void };
        AllowSetForegroundWindow(ASFW_ANY);
        // only hand over to a copy that answers; a hung or unreachable one must not stop this start
        let mut res: usize = 0;
        let ok = SendMessageTimeoutW(h, WM_COPYDATA, 0, &cds as *const _ as LPARAM, SMTO_ABORTIFHUNG | SMTO_BLOCK, 4000, &mut res) != 0 && res != 0;
        crate::log(&format!("another copy found, handed over: {}", ok));
        ok
    }
}

// ------------------------------------------------------------------ public API used by the editor
pub fn start(shared: Arc<Shared>) {
    let _ = SHARED.set(shared);
    std::thread::spawn(agent_main);
    // wait until the agent window exists so early requests are not lost
    for _ in 0..100 { if AGENT.load(Ordering::SeqCst) != 0 { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
}
pub fn request_capture(_s: &Arc<Shared>, kind: CaptureKind, delay: u32) {
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        let k = match kind { CaptureKind::Region => 0, CaptureKind::Full => 1, CaptureKind::Window => 2, CaptureKind::Scroll => 3, CaptureKind::Repeat => 4 };
        PostMessageW(agent(), WM_APP_CAPTURE, k, delay as isize);
    }
}
pub fn update_hotkeys() { unsafe { PostMessageW(agent(), WM_APP_HOTKEYS, 0, 0); } }
/// Turn the global shortcuts off while a new one is being typed in the settings
pub fn suspend_hotkeys(on: bool) { unsafe { SendMessageW(agent(), WM_APP_SUSPEND, on as usize, 0); } }
pub fn open_file(p: &std::path::Path) {
    let f = wz(&p.to_string_lossy()); let op = wz("open");
    unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), f.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL); }
}
pub fn reveal_file(p: &std::path::Path) {
    let exe = wz("explorer.exe"); let args = wz(&format!("/select,\"{}\"", p.to_string_lossy())); let op = wz("open");
    unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), exe.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL); }
}
pub fn hide_editor(s: &Shared) { unsafe { ShowWindow(editor(s), SW_HIDE); } }
pub fn show_editor(s: &Shared) {
    unsafe {
        let h = editor(s);
        if h.is_null() { return; }
        // the first time after starting next to the clock: open it as big as it was last time
        let max = IsWindowVisible(h) == 0 && crate::config::WinGeom::load().max;
        ShowWindow(h, if max { SW_SHOWMAXIMIZED } else { SW_SHOW });
        if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
        SetForegroundWindow(h);
    }
    if let Some(c) = s.ctx.get() { c.request_repaint(); }
}
pub fn notify(text: &str) {
    let mut v: Vec<u16> = text.encode_utf16().collect(); v.push(0);
    let b = Box::new(v);
    unsafe { PostMessageW(agent(), WM_APP_NOTIFY, 0, Box::into_raw(b) as isize); }
}
pub fn shutdown() { unsafe { SendMessageW(agent(), WM_APP_QUIT, 0, 0); } }
pub fn set_autostart(on: bool) {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wz("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 { return; }
        // the name used before the app was renamed
        let old = wz("Lakta"); RegDeleteValueW(key, old.as_ptr());
        let name = wz("Lamha");
        if on {
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let val = wz(&format!("\"{}\" --hidden", exe));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, val.as_ptr() as *const u8, (val.len() * 2) as u32);
        } else {
            RegDeleteValueW(key, name.as_ptr());
        }
        RegCloseKey(key);
    }
}
pub fn local_offset_secs() -> i64 {
    unsafe {
        let mut l: SYSTEMTIME = std::mem::zeroed(); let mut u: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut l); GetSystemTime(&mut u);
        let mut fl: FILETIME = std::mem::zeroed(); let mut fu: FILETIME = std::mem::zeroed();
        SystemTimeToFileTime(&l, &mut fl); SystemTimeToFileTime(&u, &mut fu);
        let a = ((fl.dwHighDateTime as i64) << 32) | fl.dwLowDateTime as i64;
        let b = ((fu.dwHighDateTime as i64) << 32) | fu.dwLowDateTime as i64;
        ((a - b) as f64 / 1e7).round() as i64
    }
}
/// Ctrl+V pressed in the editor window (egui only reports pastes of text)
pub fn ctrl_v_pressed(s: &Shared) -> bool {
    static PREV: AtomicBool = AtomicBool::new(false);
    unsafe {
        let down = GetForegroundWindow() == editor(s) && (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 && (GetAsyncKeyState('V' as i32) as u16 & 0x8000) != 0;
        let was = PREV.swap(down, Ordering::SeqCst);
        down && !was
    }
}

// ------------------------------------------------------------------ agent thread
fn agent_main() {
    unsafe {
        let cls = wz(AGENT_CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(agent_proc), hInstance: hinst(), lpszClassName: cls.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let title = wz("Lamha Agent");
        let h = CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), hinst(), std::ptr::null());
        AGENT.store(h as isize, Ordering::SeqCst);
        add_tray(h);
        register_hotkeys(h, true);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
}

fn tray_data(h: HWND) -> NOTIFYICONDATAW {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = h; nid.uID = 1;
        nid
    }
}
unsafe fn add_tray(h: HWND) {
    let mut nid = tray_data(h);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    // the small picture made for the tray, not the big one shrunk
    let sm = GetSystemMetrics(SM_CXSMICON);
    let mut icon = LoadImageW(hinst(), 1 as *const u16, IMAGE_ICON, sm, sm, LR_DEFAULTCOLOR) as HICON;
    if icon.is_null() { icon = LoadIconW(hinst(), 1 as *const u16); }
    if icon.is_null() { icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION); }
    nid.hIcon = icon;
    let tip: Vec<u16> = crate::i18n::raw("Lamha - screen capture").encode_utf16().collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(NIM_ADD, &nid);
}
unsafe fn balloon(h: HWND, text: &str) {
    UPDATE_BALLOON.store(false, Ordering::SeqCst);
    let mut nid = tray_data(h);
    nid.uFlags = NIF_INFO;
    let t: Vec<u16> = text.encode_utf16().take(250).collect();
    nid.szInfo[..t.len()].copy_from_slice(&t);
    let title: Vec<u16> = crate::i18n::raw("Lamha").encode_utf16().collect();
    nid.szInfoTitle[..title.len()].copy_from_slice(&title);
    nid.dwInfoFlags = NIIF_INFO;
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

/// Tell the person, next to the clock, that a new version can be installed
pub fn update_balloon(version: &str) {
    unsafe {
        let h = editor(SHARED.get().unwrap());
        if !h.is_null() && IsWindowVisible(h) != 0 { return; }
        balloon(agent(), &crate::i18n::raw("Lamha {} is available. Click here to update.").replacen("{}", version, 1));
        UPDATE_BALLOON.store(true, Ordering::SeqCst);
    }
}

/// A file over HTTPS, with Windows' own WinHTTP (no extra library); follows GitHub's redirect to its download server
pub fn http_get(url: &str, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Networking::WinHttp::*;
    let rest = url.strip_prefix("https://").ok_or("https only")?;
    let (host, path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/") };
    unsafe {
        let agent_name = wz(&format!("Lamha/{}", env!("CARGO_PKG_VERSION")));
        let ses = WinHttpOpen(agent_name.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if ses.is_null() { return Err(format!("{} ({})", crate::i18n::raw("No internet connection"), GetLastError())); }
        WinHttpSetTimeouts(ses, 15000, 15000, 20000, 30000);
        // Windows 7 does not turn on TLS 1.2 by itself, and GitHub needs it
        if crate::update::WIN7 { let p: u32 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_1; WinHttpSetOption(ses, WINHTTP_OPTION_SECURE_PROTOCOLS, &p as *const u32 as *const c_void, 4); }
        let close = |h: *mut c_void| { if !h.is_null() { WinHttpCloseHandle(h); } };
        let wh = wz(host);
        let con = WinHttpConnect(ses, wh.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if con.is_null() { let e = GetLastError(); close(ses); return Err(format!("{} ({})", crate::i18n::raw("Could not reach GitHub"), e)); }
        let (verb, wp) = (wz("GET"), wz(path));
        let req = WinHttpOpenRequest(con, verb.as_ptr(), wp.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
        let fail = |e: String| -> Result<Vec<u8>, String> { close(req); close(con); close(ses); Err(e) };
        if req.is_null() { return fail(format!("{} ({})", crate::i18n::raw("Could not reach GitHub"), GetLastError())); }
        let hdr = wz("Accept: application/vnd.github+json, application/octet-stream\r\n");
        WinHttpAddRequestHeaders(req, hdr.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD);
        if WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req, std::ptr::null_mut()) == 0 {
            return fail(format!("{} ({})", crate::i18n::raw("Could not reach GitHub"), GetLastError()));
        }
        let num = |what: u32| -> u64 { let mut v: u32 = 0; let mut len = 4u32; if WinHttpQueryHeaders(req, what | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut v as *mut u32 as *mut c_void, &mut len, std::ptr::null_mut()) != 0 { v as u64 } else { 0 } };
        let status = num(WINHTTP_QUERY_STATUS_CODE);
        if status != 200 { return fail(format!("GitHub: HTTP {}", status)); }
        let total = num(WINHTTP_QUERY_CONTENT_LENGTH);
        let mut out: Vec<u8> = Vec::with_capacity(total as usize);
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(req, &mut avail) == 0 { return fail(format!("{} ({})", crate::i18n::raw("The download stopped"), GetLastError())); }
            if avail == 0 { break; }
            let start = out.len(); out.resize(start + avail as usize, 0);
            let mut got = 0u32;
            if WinHttpReadData(req, out[start..].as_mut_ptr() as *mut c_void, avail, &mut got) == 0 { return fail(format!("{} ({})", crate::i18n::raw("The download stopped"), GetLastError())); }
            out.truncate(start + got as usize);
            progress(out.len() as u64, total);
            if out.len() > 200_000_000 { return fail("too large".into()); }
        }
        close(req); close(con); close(ses);
        Ok(out)
    }
}

/// Put the new program in place of this one and start it. Windows lets a running program be renamed, not overwritten.
pub fn swap_and_restart(exe: &std::path::Path, new: &std::path::Path, version: &str) -> Result<(), String> {
    if crate::update::needs_admin() {
        // ask Windows for permission and let the new copy, run as administrator, put itself in place
        unsafe {
            let args = wz(&format!("--install-update \"{}\" {} {}", exe.display(), version, std::process::id()));
            let (verb, file) = (wz("runas"), wz(&new.to_string_lossy()));
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_NOCLOSEPROCESS;
            info.lpVerb = verb.as_ptr(); info.lpFile = file.as_ptr(); info.lpParameters = args.as_ptr(); info.nShow = SW_HIDE as i32;
            if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() { let _ = std::fs::remove_file(new); return Err(crate::i18n::raw("Windows did not give permission to update").into()); }
            WaitForSingleObject(info.hProcess, 60_000);
            let mut code: u32 = 1; GetExitCodeProcess(info.hProcess, &mut code); CloseHandle(info.hProcess);
            let _ = std::fs::remove_file(new);
            if code != 0 { return Err(format!("{} ({})", crate::i18n::raw("Could not write the new version"), code)); }
        }
        std::process::Command::new(exe).arg("--updated").spawn().map_err(|e| e.to_string())?;
        return Ok(());
    }
    let dir = exe.parent().ok_or("no folder")?;
    let old = dir.join("Lamha.old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| { let _ = std::fs::remove_file(new); format!("{}: {}", crate::i18n::raw("This folder cannot be changed, so download the new version from GitHub"), e) })?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("{}: {}", crate::i18n::raw("Could not write the new version"), e));
    }
    unsafe {
        // the installed copy: keep the version in Windows' list of programs up to date
        let mut key: HKEY = std::ptr::null_mut();
        let path = wz("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lamha");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key) == 0 {
            let (n, v) = (wz("DisplayVersion"), wz(version));
            RegSetValueExW(key, n.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
            RegCloseKey(key);
        }
    }
    std::process::Command::new(exe).arg("--updated").spawn().map_err(|e| e.to_string())?;
    Ok(())
}
/// A hard crash (not a Rust panic) writes its code and the place in the program to the log before Windows reports it
pub fn log_crashes() {
    unsafe extern "system" fn filter(info: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
        let rec = &*(*info).ExceptionRecord;
        let addr = rec.ExceptionAddress as usize;
        let mut module: HMODULE = std::ptr::null_mut();
        let mut name = [0u16; 260];
        let mut base = 0usize;
        if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, addr as *const u16, &mut module) != 0 {
            let n = GetModuleFileNameW(module, name.as_mut_ptr(), 260) as usize;
            base = module as usize;
            let path = String::from_utf16_lossy(&name[..n]);
            crate::log(&format!("CRASH code {:#010x} at {} + {:#x} (address {:#x}), info {:?}", rec.ExceptionCode as u32, path, addr - base, addr, &rec.ExceptionInformation[..(rec.NumberParameters as usize).min(3)]));
        } else {
            crate::log(&format!("CRASH code {:#010x} at address {:#x}", rec.ExceptionCode as u32, addr));
        }
        let _ = base;
        let code = rec.ExceptionCode as u32;
        crate::crashlog::add("Crash", &format!("{} (code {:#010x})", crate::crashlog::code_name(code), code));
        // the entry is written: the "closed unexpectedly" mark would only repeat it
        crate::crashlog::clean_exit();
        0 // EXCEPTION_CONTINUE_SEARCH: Windows still shows its own report
    }
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(filter)); }
}
/// A message box from Windows itself, for when the window cannot be drawn
pub fn error_box(text: &str) {
    unsafe {
        let (t, c) = (wz(text), wz(&crate::i18n::raw("Lamha")));
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONERROR | MB_OK | MB_SETFOREGROUND);
    }
}
/// "Windows 11 23H2 (build 22631)" for the log
pub fn os_version() -> String {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wz("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut key) != 0 { return "Windows (unknown)".into(); }
        let read = |name: &str| -> String {
            let n = wz(name); let mut buf = [0u16; 128]; let mut len = (buf.len() * 2) as u32; let mut ty = 0u32;
            if RegQueryValueExW(key, n.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut len) == 0 && ty == REG_SZ {
                String::from_utf16_lossy(&buf[..(len as usize / 2)]).trim_end_matches('\0').to_string()
            } else { String::new() }
        };
        let (build, disp, name) = (read("CurrentBuild"), read("DisplayVersion"), read("ProductName"));
        RegCloseKey(key);
        // Windows 11 still calls itself Windows 10 in ProductName
        let name = if build.parse::<u32>().unwrap_or(0) >= 22000 { name.replace("Windows 10", "Windows 11") } else { name };
        format!("{} {} (build {})", name, disp, build)
    }
}
/// The Pictures folder as Windows knows it
pub fn known_pictures() -> Option<std::path::PathBuf> {
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        let ok = SHGetKnownFolderPath(&FOLDERID_Pictures, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null();
        let r = if ok { let mut n = 0; while *p.add(n) != 0 { n += 1; } Some(std::path::PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))) } else { None };
        if !p.is_null() { windows_sys::Win32::System::Com::CoTaskMemFree(p as *const c_void); }
        r
    }
}
/// A web page in the default browser
pub fn open_url(u: &str) { unsafe { let (op, w) = (wz("open"), wz(u)); ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), w.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL); } }
/// Run as administrator by an update of a copy in Program Files: put this program in place of `target`.
/// Returns the exit code: 0 when done.
pub fn install_update(target: &str, version: &str, old_pid: Option<u32>) -> i32 {
    let target = std::path::PathBuf::from(target);
    // only ever replaces an existing Lamha.exe
    if !target.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("Lamha.exe")).unwrap_or(false) || !target.is_file() { return 2; }
    let Ok(me) = std::env::current_exe() else { return 3 };
    let Some(dir) = target.parent() else { return 2 };
    let old = dir.join("Lamha.old.exe");
    let _ = std::fs::remove_file(&old);
    if std::fs::rename(&target, &old).is_err() { return 4; }
    if std::fs::copy(&me, &target).is_err() { let _ = std::fs::rename(&old, &target); return 5; }
    unsafe {
        // The running old copy holds Lamha.old.exe until it closes, and the new copy, run without
        // administrator rights, may not delete it from Program Files. So a helper with those rights
        // waits for the old copy to close and then deletes it; a restart of Windows is the fallback.
        let o = wz(&old.to_string_lossy());
        if std::fs::remove_file(&old).is_err() {
            MoveFileExW(o.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
            // older versions do not say which process they are (0): then it simply keeps trying for a while
            let _ = std::process::Command::new(&me).arg("--remove-old").arg(&old).arg(old_pid.unwrap_or(0).to_string()).spawn();
        }
        let mut key: HKEY = std::ptr::null_mut();
        let path = wz("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lamha");
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_SET_VALUE | KEY_WOW64_64KEY, &mut key) == 0 {
            let (n, v) = (wz("DisplayVersion"), wz(version));
            RegSetValueExW(key, n.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
            RegCloseKey(key);
        }
    }
    0
}
/// After an update the new copy waits for the old one to close before it takes over
pub fn wait_for_previous() {
    unsafe {
        let cls = wz(AGENT_CLASS);
        for _ in 0..75 { if FindWindowW(cls.as_ptr(), std::ptr::null()).is_null() { return; } std::thread::sleep(std::time::Duration::from_millis(200)); }
    }
}

fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    let s = s.trim(); if s.is_empty() { return None; }
    let mut mods = 0u32; let mut vk = 0u32;
    for part in s.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL, "shift" => mods |= MOD_SHIFT, "alt" => mods |= MOD_ALT, "win" => mods |= MOD_WIN,
            "printscreen" | "prtsc" | "print" => vk = VK_SNAPSHOT as u32,
            "space" => vk = VK_SPACE as u32, "tab" => vk = VK_TAB as u32, "insert" | "ins" => vk = VK_INSERT as u32, "delete" | "del" => vk = VK_DELETE as u32,
            "home" => vk = VK_HOME as u32, "end" => vk = VK_END as u32, "pageup" => vk = VK_PRIOR as u32, "pagedown" => vk = VK_NEXT as u32,
            "pause" => vk = VK_PAUSE as u32, "scrolllock" => vk = VK_SCROLL as u32,
            p if p.len() == 1 => { let c = p.chars().next().unwrap().to_ascii_uppercase(); if c.is_ascii_alphanumeric() { vk = c as u32; } }
            p if p.starts_with('f') && p[1..].parse::<u32>().is_ok() => { let n = p[1..].parse::<u32>().unwrap(); if (1..=24).contains(&n) { vk = VK_F1 as u32 + n - 1; } }
            p if p.starts_with("num") && p[3..].parse::<u32>().is_ok() => { let n = p[3..].parse::<u32>().unwrap(); if n <= 9 { vk = VK_NUMPAD0 as u32 + n; } }
            _ => return None,
        }
    }
    if vk == 0 { None } else { Some((mods, vk)) }
}
const HK_NAMES: [&str; 6] = ["region", "full", "window", "scroll", "repeat", "paste"];
fn name_unused() {}
unsafe fn register_hotkeys(h: HWND, first: bool) {
    for id in 1..=7 { UnregisterHotKey(h, id); }
    let s = SHARED.get().unwrap().settings.lock().unwrap().clone();
    let mut failed = Vec::new();
    let mut status: Vec<(String, bool)> = Vec::new();
    for (id, _name, key) in [(1, "region", s.hk_region.clone()), (2, "full screen", s.hk_full.clone()), (3, "window", s.hk_window.clone()), (4, "scrolling", s.hk_scroll.clone()), (5, "repeat", s.hk_repeat.clone()), (7, "paste", s.hk_paste.clone())] {
        if key.trim().is_empty() { continue; }
        match parse_hotkey(&key) {
            Some((m, vk)) => { let ok = RegisterHotKey(h, id, m | MOD_NOREPEAT, vk) != 0; if !ok { failed.push(key.clone()); } status.push((HK_NAMES[if id == 7 { 5 } else { id as usize - 1 }].into(), ok)); }
            None => { failed.push(key.clone()); status.push((HK_NAMES[if id == 7 { 5 } else { id as usize - 1 }].into(), false)); }
        }
    }
    if s.prtsc != "none" && s.use_print_screen {
        let ok = RegisterHotKey(h, 6, MOD_NOREPEAT, VK_SNAPSHOT as u32) != 0;
        if !ok && !first { failed.push("Print Screen".into()); }
        status.push(("prtsc".into(), ok));
    }
    let _ = name_unused();
    *SHARED.get().unwrap().hk_status.lock().unwrap() = status;
    if !failed.is_empty() { SHARED.get().unwrap().toast(crate::i18n::trf("These shortcuts are taken by another program: {}", &[&failed.join(", ")])); }
}

unsafe extern "system" fn agent_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
    let tb = *TASKBAR_CREATED.get_or_init(|| { let s = wz("TaskbarCreated"); RegisterWindowMessageW(s.as_ptr()) });
    if msg == tb { add_tray(h); return 0; }
    match msg {
        WM_HOTKEY if wp == 7 => { open_clipboard_now(); 0 }
        WM_HOTKEY => {
            let pk = SHARED.get().unwrap().settings.lock().unwrap().prtsc.clone();
            let kind = match (wp, pk.as_str()) {
                (6, "full") => CaptureKind::Full, (6, "window") => CaptureKind::Window, (6, "scroll") => CaptureKind::Scroll, (6, _) => CaptureKind::Region,
                (1, _) => CaptureKind::Region, (2, _) => CaptureKind::Full, (3, _) => CaptureKind::Window, (4, _) => CaptureKind::Scroll, _ => CaptureKind::Repeat };
            do_capture(kind, 0); 0
        }
        WM_APP_CAPTURE => {
            let kind = match wp { 1 => CaptureKind::Full, 2 => CaptureKind::Window, 3 => CaptureKind::Scroll, 4 => CaptureKind::Repeat, _ => CaptureKind::Region };
            do_capture(kind, lp as u32); 0
        }
        WM_APP_HOTKEYS => { register_hotkeys(h, false); 0 }
        // Windows is shutting down or signing out: that ends Lamha too, but it is not a crash
        WM_ENDSESSION => { if wp != 0 { crate::crashlog::clean_exit(); } 0 }
        WM_APP_SUSPEND => { if wp == 1 { for id in 1..=7 { UnregisterHotKey(h, id); } } else { register_hotkeys(h, false); } 0 }
        WM_APP_NOTIFY => { let b = Box::from_raw(lp as *mut Vec<u16>); balloon(h, &String::from_utf16_lossy(&b[..b.len().saturating_sub(1)])); 0 }
        WM_APP_QUIT => { let nid = tray_data(h); Shell_NotifyIconW(NIM_DELETE, &nid); PostQuitMessage(0); 0 }
        WM_COPYDATA => {
            let cds = &*(lp as *const COPYDATASTRUCT);
            let sh = SHARED.get().unwrap();
            if cds.dwData == 0x4C414B54 && cds.cbData > 0 {
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2));
                for p in s.split('\n') {
                    let p = std::path::PathBuf::from(p);
                    // the editor opens it, so it can ask about PDF pages and very large pictures
                    sh.push(Incoming { img: image::RgbaImage::new(0, 0), name: String::new(), path: Some(p.clone()), autosaved: false });
                }
            }
            show_editor(sh); 1
        }
        WM_TRAY => {
            let ev = (lp & 0xFFFF) as u32;
            let sh = SHARED.get().unwrap();
            if ev == WM_LBUTTONUP { show_editor(sh); }
            if ev == NIN_BALLOONUSERCLICK {
                if UPDATE_BALLOON.swap(false, Ordering::SeqCst) { sh.update_prompt.store(true, Ordering::SeqCst); show_editor(sh); }
                else if let Some(p) = LAST_SAVED.lock().unwrap().clone() { reveal_file(&p); }
            }
            if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU { tray_menu(h); }
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
fn open_clipboard_now() {
    let sh = SHARED.get().unwrap();
    if crate::platform::open_clipboard(sh) { show_editor(sh); }
    else { unsafe { balloon(agent(), tx("There is no image in the clipboard")); } }
}
unsafe fn tray_menu(h: HWND) {
    let m = CreatePopupMenu();
    let s = SHARED.get().unwrap().settings.lock().unwrap().clone();
    let items: [(usize, String); 10] = [
        (1, format!("{}\t{}", tx("Capture region"), s.hk_region)), (2, format!("{}\t{}", tx("Full screen"), s.hk_full)), (3, format!("{}\t{}", tx("Window"), s.hk_window)),
        (4, format!("{}\t{}", tx("Scrolling capture"), s.hk_scroll)), (5, tx("Region after 3 seconds").into()), (6, format!("{}\t{}", tx("Open image from clipboard"), s.hk_paste)), (9, tx("Open Lamha").into()), (10, tx("Open save folder").into()), (11, tx("Settings").into()), (99, tx("Exit").into()),
    ];
    for (id, t) in items.iter() {
        if *id == 6 || *id == 9 || *id == 99 { AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null()); }
        let wt = wz(t); AppendMenuW(m, MF_STRING, *id, wt.as_ptr());
    }
    let mut pt: POINT = std::mem::zeroed(); GetCursorPos(&mut pt);
    SetForegroundWindow(h);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, std::ptr::null());
    PostMessageW(h, WM_NULL, 0, 0);
    DestroyMenu(m);
    let sh = SHARED.get().unwrap();
    match cmd {
        1 => do_capture(CaptureKind::Region, 0), 2 => do_capture(CaptureKind::Full, 0), 3 => do_capture(CaptureKind::Window, 0),
        4 => do_capture(CaptureKind::Scroll, 0), 5 => do_capture(CaptureKind::Region, 3),
        6 => open_clipboard_now(),
        9 => show_editor(sh),
        10 => { let _ = std::fs::create_dir_all(&s.save_dir); let d = wz(&s.save_dir); let op = wz("open"); ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), d.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL); }
        11 => { sh.open_settings.store(true, Ordering::SeqCst); show_editor(sh); }
        99 => { sh.exit_req.store(true, Ordering::SeqCst); show_editor(sh); }
        _ => {}
    }
}

// ------------------------------------------------------------------ screen grabbing
fn virtual_screen() -> RECT {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN); let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT { left: x, top: y, right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN) }
    }
}
/// Raw BGRA pixels of a screen rectangle
fn grab_bgra(r: RECT) -> (Vec<u8>, i32, i32) {
    unsafe {
        let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        let sdc = GetDC(std::ptr::null_mut());
        let mdc = CreateCompatibleDC(sdc);
        let bmp = CreateCompatibleBitmap(sdc, w, h);
        let old = SelectObject(mdc, bmp);
        BitBlt(mdc, 0, 0, w, h, sdc, r.left, r.top, SRCCOPY | CAPTUREBLT);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w; bi.bmiHeader.biHeight = -h; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        GetDIBits(mdc, bmp, 0, h as u32, buf.as_mut_ptr() as *mut c_void, &mut bi, DIB_RGB_COLORS);
        SelectObject(mdc, old); DeleteObject(bmp); DeleteDC(mdc); ReleaseDC(std::ptr::null_mut(), sdc);
        (buf, w, h)
    }
}
fn bgra_to_image(buf: &[u8], w: i32, h: i32) -> RgbaImage {
    let mut out = Vec::with_capacity(buf.len());
    for p in buf.chunks_exact(4) { out.extend_from_slice(&[p[2], p[1], p[0], 255]); }
    RgbaImage::from_raw(w as u32, h as u32, out).unwrap()
}
fn grab(r: RECT) -> RgbaImage { let (b, w, h) = grab_bgra(r); bgra_to_image(&b, w, h) }

fn monitor_at(pt: POINT) -> RECT {
    unsafe {
        let m = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed(); mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut mi); mi.rcMonitor
    }
}

// ------------------------------------------------------------------ capture flow
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action { Edit, Save, Copy, SaveCopy, Scroll, Default }
fn default_action() -> Action {
    Action::Default
}

fn do_capture(kind: CaptureKind, delay: u32) {
    if BUSY.swap(true, Ordering::SeqCst) { return; }
    let sh = SHARED.get().unwrap().clone();
    unsafe {
        let ed = editor(&sh);
        let was_visible = !ed.is_null() && IsWindowVisible(ed) != 0 && IsIconic(ed) == 0;
        if was_visible { ShowWindow(ed, SW_HIDE); std::thread::sleep(std::time::Duration::from_millis(280)); }
        if delay > 0 { std::thread::sleep(std::time::Duration::from_secs(delay as u64)); }
        let mut pt: POINT = std::mem::zeroed(); GetCursorPos(&mut pt);
        let vs = virtual_screen();
        let mut shot: Option<(Vec<u8>, i32, i32)> = None;
        let last = *LAST_REGION.lock().unwrap();
        let result: Option<(RECT, Action)> = match kind {
            CaptureKind::Full => Some((monitor_at(pt), default_action())),
            CaptureKind::Repeat if last.is_some() => Some((last.unwrap(), default_action())),
            _ => {
                let s = grab_bgra(vs);
                let r = run_overlay(&s, vs, kind);
                shot = Some(s);
                r
            }
        };
        let Some((r, action)) = result else {
            if was_visible { ShowWindow(ed, SW_SHOW); }
            BUSY.store(false, Ordering::SeqCst); return;
        };
        if action != Action::Scroll && kind != CaptureKind::Full { *LAST_REGION.lock().unwrap() = Some(r); }
        let img = if action == Action::Scroll {
            std::thread::sleep(std::time::Duration::from_millis(150));
            scroll_capture(r)
        } else if let Some((buf, w, _h)) = &shot {
            // cut the selection from the frozen screenshot
            let (x0, y0) = ((r.left - vs.left).max(0), (r.top - vs.top).max(0));
            let (cw, ch) = ((r.right - r.left).min(*w - x0).max(1), (r.bottom - r.top).max(1));
            let mut out = Vec::with_capacity((cw * ch * 4) as usize);
            for y in y0..(y0 + ch).min(vs.bottom - vs.top) {
                let row = &buf[((y * w + x0) * 4) as usize..((y * w + x0 + cw) * 4) as usize];
                for p in row.chunks_exact(4) { out.extend_from_slice(&[p[2], p[1], p[0], 255]); }
            }
            let rows = out.len() as i32 / (cw * 4);
            if rows < 1 || cw < 2 { None } else { RgbaImage::from_raw(cw as u32, rows as u32, out) }
        } else { Some(grab(r)) };
        BUSY.store(false, Ordering::SeqCst);
        let Some(img) = img else { if was_visible { ShowWindow(ed, SW_SHOW); } return; };
        deliver(&sh, img, if action == Action::Scroll { default_action() } else { action }, was_visible);
    }
}

fn deliver(sh: &Arc<Shared>, img: RgbaImage, action: Action, was_visible: bool) {
    let s = sh.settings.lock().unwrap().clone();
    let name = crate::config::capture_name(&s.name_prefix);
    let mut msgs = Vec::new();
    // what to do: one button, or the choices ticked in the settings
    let (edit, save, copy) = match action {
        Action::Edit => (true, false, false), Action::Save => (false, true, false), Action::Copy => (false, false, true), Action::SaveCopy => (false, true, true),
        Action::Default | Action::Scroll => { let none = !s.after_edit && !s.after_save && !s.after_copy; (s.after_edit || none, s.after_save, s.after_copy) }
    };
    if copy {
        let data = arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: std::borrow::Cow::Borrowed(img.as_raw()) };
        match arboard::Clipboard::new().and_then(|mut c| c.set_image(data)) { Ok(()) => msgs.push(tx("Image copied to the clipboard").to_string()), Err(e) => msgs.push(format!("{}: {}", tx("Copy failed"), e)) }
    }
    // saved when asked for, and also for every capture when automatic saving is on
    let mut saved: Option<std::path::PathBuf> = None;
    if save || s.auto_save {
        match crate::platform::save_capture(sh, &img, &name) {
            Ok(p) => { msgs.push(format!("{}: {}\n{}", tx("Saved"), p.display(), tx("Click here to open the folder"))); *LAST_SAVED.lock().unwrap() = Some(p.clone()); saved = Some(p); }
            Err(e) => msgs.push(format!("{}: {}", tx("Could not save"), e)),
        }
    }
    if edit {
        if let Some(p) = &saved { sh.toast(format!("{}: {}", tx("Saved"), p.display())); }
        let nm = saved.as_ref().and_then(|p| p.file_stem()).map(|x| x.to_string_lossy().to_string()).unwrap_or(name);
        sh.push(Incoming { img, name: nm, autosaved: saved.is_some(), path: saved });
        show_editor(sh);
        return;
    }
    unsafe {
        if was_visible { ShowWindow(editor(sh), SW_SHOW); }
        balloon(agent(), &msgs.join("\n"));
    }
}

// ------------------------------------------------------------------ scrolling capture
/// share of almost-black pixels, sampled
fn dark_share(img: &RgbaImage) -> f32 {
    let (w, h) = img.dimensions();
    let (mut n, mut dark) = (0u32, 0u32);
    let step = ((w * h) / 4000).max(1) as usize;
    for (i, p) in img.pixels().enumerate() {
        if i % step != 0 { continue; }
        n += 1;
        if (p[0] as u32 + p[1] as u32 + p[2] as u32) < 24 { dark += 1; }
    }
    if n == 0 { 0.0 } else { dark as f32 / n as f32 }
}
/// Picture of the window under the region, drawn by the window itself (works for some
/// hardware-accelerated windows that come out black from a screen copy)
fn grab_printwindow(r: RECT) -> Option<RgbaImage> {
    unsafe {
        let c = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
        let hw = GetAncestor(WindowFromPoint(c), GA_ROOT);
        if hw.is_null() { return None; }
        let mut wr: RECT = std::mem::zeroed(); GetWindowRect(hw, &mut wr);
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        if w <= 0 || h <= 0 { return None; }
        let sdc = GetDC(std::ptr::null_mut());
        let mdc = CreateCompatibleDC(sdc);
        let bmp = CreateCompatibleBitmap(sdc, w, h);
        let old = SelectObject(mdc, bmp);
        let ok = PrintWindow(hw, mdc, PW_RENDERFULLCONTENT) != 0;
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w; bi.bmiHeader.biHeight = -h; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        GetDIBits(mdc, bmp, 0, h as u32, buf.as_mut_ptr() as *mut c_void, &mut bi, DIB_RGB_COLORS);
        SelectObject(mdc, old); DeleteObject(bmp); DeleteDC(mdc); ReleaseDC(std::ptr::null_mut(), sdc);
        if !ok { return None; }
        let full = bgra_to_image(&buf, w, h);
        let (x0, y0) = ((r.left - wr.left).max(0) as u32, (r.top - wr.top).max(0) as u32);
        let (cw, ch) = (((r.right - r.left) as u32).min(w as u32 - x0.min(w as u32)), ((r.bottom - r.top) as u32).min(h as u32 - y0.min(h as u32)));
        if cw < 2 || ch < 2 { return None; }
        Some(image::imageops::crop_imm(&full, x0, y0, cw, ch).to_image())
    }
}
struct ScrollLog(Option<std::fs::File>);
impl ScrollLog {
    fn new() -> ScrollLog {
        let d = crate::config::config_dir(); let _ = std::fs::create_dir_all(&d);
        ScrollLog(std::fs::File::create(d.join("scroll-log.txt")).ok())
    }
    fn line(&mut self, t: String) { use std::io::Write; if let Some(f) = &mut self.0 { let _ = writeln!(f, "{}", t); } }
}

// small "scrolling..." window, kept out of the pictures
thread_local! { static PROG_TEXT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) }; }
unsafe extern "system" fn prog_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => { SCROLL_STOP.store(true, Ordering::SeqCst); 0 }
        WM_SETCURSOR => { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND)); 1 }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let mut rc: RECT = std::mem::zeroed(); GetClientRect(h, &mut rc);
            let br = CreateSolidBrush(0x00302620); FillRect(hdc, &rc, br); DeleteObject(br);
            let hf = CreateFontW(-16, 0, 0, 0, 500, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wz("Segoe UI").as_ptr());
            let of = SelectObject(hdc, hf);
            SetBkMode(hdc, TRANSPARENT as i32); SetTextColor(hdc, 0x00FFFFFF);
            PROG_TEXT.with(|t| { let t = t.borrow(); DrawTextW(hdc, t.as_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | if crate::i18n::rtl() { DT_RTLREADING } else { 0 }); });
            SelectObject(hdc, of); DeleteObject(hf);
            EndPaint(h, &ps); 0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
unsafe fn prog_window(r: RECT) -> HWND {
    static REG: std::sync::Once = std::sync::Once::new();
    let cls = wz("LamhaScrollProgress");
    REG.call_once(|| { let wc = WNDCLASSW { lpfnWndProc: Some(prog_proc), hInstance: hinst(), lpszClassName: cls.as_ptr(), ..std::mem::zeroed() }; RegisterClassW(&wc); });
    let (w, h) = (520, 40);
    let m = monitor_at(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
    let x = ((r.left + r.right) / 2 - w / 2).clamp(m.left, m.right - w);
    // below the area when there is room, else above it, else in the top corner of the screen
    let y = if r.bottom + h + 12 < m.bottom { r.bottom + 10 } else if r.top - h - 12 > m.top { r.top - h - 10 } else { m.top + 8 };
    let x = if y == m.top + 8 { m.right - w - 8 } else { x };
    let hw = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls.as_ptr(), cls.as_ptr(), WS_POPUP, x, y, w, h, std::ptr::null_mut(), std::ptr::null_mut(), hinst(), std::ptr::null());
    SetWindowDisplayAffinity(hw, WDA_EXCLUDEFROMCAPTURE);
    ShowWindow(hw, SW_SHOWNOACTIVATE);
    hw
}
unsafe fn prog_set(hw: HWND, t: String) {
    PROG_TEXT.with(|p| *p.borrow_mut() = wz(&t));
    InvalidateRect(hw, std::ptr::null(), 1);
    pump();
}
unsafe fn pump() {
    let mut msg: MSG = std::mem::zeroed();
    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
}
unsafe fn wait_pumping(ms: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end { pump(); std::thread::sleep(std::time::Duration::from_millis(15)); }
}
fn stop_pressed() -> bool { unsafe { SCROLL_STOP.load(Ordering::SeqCst) || (GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000) != 0 } }

unsafe fn class_of(h: HWND) -> String {
    if h.is_null() { return "-".into(); }
    let mut cls = [0u16; 96];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 96) as usize;
    String::from_utf16_lossy(&cls[..n])
}
/// How the page is moved down: 0 the real mouse wheel, 1 a wheel message to the window, 2 the Down key
unsafe fn scroll_once(method: u8, notches: i32, target: HWND, root: HWND, at: POINT) -> String {
    match method {
        0 => {
            SetCursorPos(at.x, at.y);
            let mut inp: INPUT = std::mem::zeroed();
            inp.r#type = INPUT_MOUSE;
            inp.Anonymous.mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: (-(WHEEL_DELTA as i32) * notches) as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 };
            let n = SendInput(1, &inp, std::mem::size_of::<INPUT>() as i32);
            if n == 1 { String::new() } else { format!(" sendinput failed {}", GetLastError()) }
        }
        1 => {
            let delta = (-(WHEEL_DELTA as i32) * notches) as i16 as u16 as u32;
            let wp = (delta << 16) as WPARAM;
            let lp = (((at.y as u32 & 0xFFFF) << 16) | (at.x as u32 & 0xFFFF)) as LPARAM;
            let ok = PostMessageW(target, WM_MOUSEWHEEL, wp, lp);
            if ok != 0 { String::new() } else { format!(" postmessage failed {}", GetLastError()) }
        }
        _ => {
            if GetForegroundWindow() != root { return " keys skipped: window not in front".into(); }
            let presses = (notches.unsigned_abs() * 3).max(1);
            let key = if notches >= 0 { VK_DOWN } else { VK_UP };
            for _ in 0..presses {
                let mut k: [INPUT; 2] = std::mem::zeroed();
                k[0].r#type = INPUT_KEYBOARD; k[0].Anonymous.ki = KEYBDINPUT { wVk: key, wScan: 0, dwFlags: 0, time: 0, dwExtraInfo: 0 };
                k[1].r#type = INPUT_KEYBOARD; k[1].Anonymous.ki = KEYBDINPUT { wVk: key, wScan: 0, dwFlags: KEYEVENTF_KEYUP, time: 0, dwExtraInfo: 0 };
                SendInput(2, k.as_ptr(), std::mem::size_of::<INPUT>() as i32);
                wait_pumping(12);
            }
            String::new()
        }
    }
}
const METHOD_NAMES: [&str; 3] = ["wheel", "wheel message", "down key"];

/// A frame of the area; a black frame after a good first one is taken again, or read from the window itself
unsafe fn grab_scroll_frame(r: RECT, i: usize, first_dark: f32, use_pw: &mut bool, log: &mut ScrollLog) -> Option<RgbaImage> {
    let mut f = if *use_pw { grab_printwindow(r).unwrap_or_else(|| grab(r)) } else { grab(r) };
    let mut d = dark_share(&f);
    if d > 0.97 && first_dark < 0.9 {
        for k in 0..4 { wait_pumping(250); f = grab(r); d = dark_share(&f); log.line(format!("frame {} black, retry {} dark {:.2}", i, k, d)); if d < 0.97 { break; } }
        if d > 0.97 { if let Some(pf) = grab_printwindow(r) { let pd = dark_share(&pf); log.line(format!("frame {} printwindow dark {:.2}", i, pd)); if pd < 0.97 { f = pf; d = pd; *use_pw = true; } } }
        if d > 0.97 { log.line(format!("frame {} still black, skipped", i)); return None; }
    }
    Some(f)
}

fn scroll_capture(r: RECT) -> Option<RgbaImage> {
    use crate::ops::Shift;
    let s = SHARED.get().unwrap().settings.lock().unwrap().clone();
    let mut log = ScrollLog::new();
    log.line(format!("Lamha {}  scroll capture", env!("CARGO_PKG_VERSION")));
    log.line(format!("area {} {} {} {}  size {}x{}  notches {} delay {} max {} manual {}", r.left, r.top, r.right, r.bottom, r.right - r.left, r.bottom - r.top, s.scroll_notches, s.scroll_delay_ms, s.scroll_max_frames, s.scroll_manual));
    SCROLL_STOP.store(false, Ordering::SeqCst);
    unsafe {
        let at = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
        SetCursorPos(at.x, at.y);
        let target = WindowFromPoint(at);
        let root = if target.is_null() { target } else { GetAncestor(target, GA_ROOT) };
        let dpi = if root.is_null() { 0 } else { dpi_for_window(root) };
        log.line(format!("under the mouse: {} in {}  dpi {} ({}%)", class_of(target), class_of(root), dpi, dpi * 100 / 96));
        // the wheel and the keys go to the window in front, so bring that window forward first
        let front = if root.is_null() { 0 } else { SetForegroundWindow(root) };
        log.line(format!("bring to front: {}  front now: {}", if front != 0 { "ok" } else { "refused" }, class_of(GetForegroundWindow())));
        let prog = prog_window(r);
        let label = |n: usize| crate::i18n::raw("Scrolling: {} screens. Click here or press Esc to stop.").replacen("{}", &n.to_string(), 1);
        let manual_label = |n: usize| crate::i18n::raw("Scroll the window yourself, slowly: {} screens. Esc or click here when done.").replacen("{}", &n.to_string(), 1);
        prog_set(prog, label(1));
        wait_pumping(150);
        let first = grab(r);
        let first_dark = dark_share(&first);
        log.line(format!("frame 0 {}x{} dark {:.2}", first.width(), first.height(), first_dark));
        let mut frames = vec![first];
        let mut moves: Vec<(usize, usize, usize)> = Vec::new();
        let mut use_pw = false;
        let mut method: u8 = if s.scroll_manual { 3 } else { 0 };
        let mut notches = s.scroll_notches.clamp(1, 15) as i32;
        let (mut same, mut lost) = (0, 0);
        let max = s.scroll_max_frames.max(2) as usize;
        let mut i = 0usize;
        // ---- automatic: the app scrolls
        while method < 3 && frames.len() < max {
            i += 1;
            if stop_pressed() { log.line("stopped by user".into()); break; }
            let note = scroll_once(method, notches, target, root, at);
            wait_pumping(s.scroll_delay_ms as u64);
            if stop_pressed() { log.line("stopped by user".into()); break; }
            let Some(f) = grab_scroll_frame(r, i, first_dark, &mut use_pw, &mut log) else { lost += 1; if lost >= 3 { break; } continue };
            let res = crate::ops::find_shift2(frames.last().unwrap(), &f);
            log.line(format!("frame {} {} x{}{}  {:?}", i, METHOD_NAMES[method as usize], notches, note, res));
            match res {
                Shift::Same if frames.len() == 1 => {
                    // nothing moved at all: try another way to scroll this window
                    method += 1;
                    if method == 2 && GetForegroundWindow() != root { method = 3; }
                    if method < 3 { log.line(format!("nothing moved, trying {}", METHOD_NAMES[method as usize])); } else { log.line("nothing moved with any method".into()); }
                }
                Shift::Same => { same += 1; if same >= 2 { log.line("no more movement: end of the page".into()); break; } }
                Shift::Moved { top, bot, s: sh, .. } => {
                    same = 0; lost = 0;
                    moves.push((top, bot, sh)); frames.push(f);
                    prog_set(prog, label(frames.len()));
                    // keep a good overlap: smaller steps when most of the view moved, bigger when little did
                    let mid = frames[0].height() as usize - top - bot;
                    if sh * 10 > mid * 6 && notches > 1 { notches -= 1; log.line(format!("big step, now x{}", notches)); }
                    else if sh * 10 < mid * 2 && notches < 12 { notches += 1; log.line(format!("small step, now x{}", notches)); }
                }
                Shift::NoMatch { .. } => {
                    lost += 1;
                    if lost >= 4 { log.line("could not join the pictures, stopping".into()); break; }
                    // probably moved past the overlap: go back and take smaller steps
                    scroll_once(method, -notches, target, root, at);
                    notches = (notches / 2).max(1);
                    wait_pumping(s.scroll_delay_ms as u64);
                    log.line(format!("no overlap found, went back, now x{}", notches));
                    if notches == 1 && lost >= 2 { method = 3; log.line("switching to scroll-it-yourself".into()); }
                }
            }
        }
        // ---- by hand: the person scrolls, the app follows
        if method >= 3 && !stop_pressed() && frames.len() < max {
            log.line("scroll-it-yourself mode".into());
            prog_set(prog, manual_label(frames.len()));
            let mut idle = std::time::Instant::now();
            let mut slow_note = false;
            while frames.len() < max {
                if stop_pressed() { log.line("stopped by user".into()); break; }
                wait_pumping(110);
                i += 1;
                let Some(f) = grab_scroll_frame(r, i, first_dark, &mut use_pw, &mut log) else { continue };
                match crate::ops::find_shift2(frames.last().unwrap(), &f) {
                    Shift::Same => { if idle.elapsed().as_secs() > 25 { log.line("no movement for 25 s, finishing".into()); break; } }
                    Shift::Moved { top, bot, s: sh, err } => {
                        log.line(format!("frame {} by hand  moved {} (err {:.1})", i, sh, err));
                        moves.push((top, bot, sh)); frames.push(f); idle = std::time::Instant::now();
                        if slow_note { slow_note = false; }
                        prog_set(prog, manual_label(frames.len()));
                    }
                    res @ Shift::NoMatch { .. } => {
                        log.line(format!("frame {} by hand  {:?}", i, res));
                        if !slow_note { slow_note = true; prog_set(prog, crate::i18n::raw("Too fast. Scroll back up a little, then go on slowly.").to_string()); }
                    }
                }
            }
        }
        DestroyWindow(prog);
        pump();
        log.line(format!("joined {} screens", frames.len()));
        let out = crate::ops::stitch_moves(&frames, &moves);
        if let Some(o) = &out { log.line(format!("result {} x {}", o.width(), o.height())); }
        out
    }
}

// ------------------------------------------------------------------ selection overlay
struct Ov {
    vs: RECT, w: i32, h: i32, kind: CaptureKind,
    bright: HBITMAP, dim: HBITMAP, back: HBITMAP,
    sel: Option<RECT>, start: Option<POINT>, cur: POINT, hover: Option<RECT>, windows: Vec<RECT>,
    bar: bool, buttons: Vec<(RECT, Option<Action>)>,
    done: bool, result: Option<(RECT, Action)>,
}
thread_local! { static OV: RefCell<Option<Ov>> = const { RefCell::new(None) }; }

unsafe fn make_dib(buf: &[u8], w: i32, h: i32, k: f32) -> HBITMAP {
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w; bi.bmiHeader.biHeight = -h; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut c_void = std::ptr::null_mut();
    let hb = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if !bits.is_null() {
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, buf.len());
        if k >= 0.999 { dst.copy_from_slice(buf); } else { for (d, s) in dst.iter_mut().zip(buf) { *d = (*s as f32 * k) as u8; } }
    }
    hb
}
unsafe extern "system" fn enum_cb(h: HWND, lp: LPARAM) -> BOOL {
    let v = &mut *(lp as *mut Vec<RECT>);
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 { return 1; }
    let mut pid = 0u32; GetWindowThreadProcessId(h, &mut pid);
    if pid == GetCurrentProcessId() { return 1; }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut c_void, 4);
    if cloaked != 0 { return 1; }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 64) as usize;
    let cname = String::from_utf16_lossy(&cls[..n]);
    if cname == "Progman" || cname == "WorkerW" { return 1; }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TRANSPARENT != 0 { return 1; }
    if GetWindowTextLengthW(h) == 0 && ex & WS_EX_TOOLWINDOW != 0 { return 1; }
    let mut r: RECT = std::mem::zeroed();
    if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut _ as *mut c_void, std::mem::size_of::<RECT>() as u32) != 0 { GetWindowRect(h, &mut r); }
    if r.right - r.left > 20 && r.bottom - r.top > 20 { v.push(r); }
    1
}

fn run_overlay(shot: &(Vec<u8>, i32, i32), vs: RECT, kind: CaptureKind) -> Option<(RECT, Action)> {
    unsafe {
        let (buf, w, h) = (&shot.0, shot.1, shot.2);
        let mut windows: Vec<RECT> = Vec::new();
        EnumWindows(Some(enum_cb), &mut windows as *mut _ as LPARAM);
        // convert to overlay (client) coordinates
        let windows: Vec<RECT> = windows.into_iter().map(|r| RECT { left: r.left - vs.left, top: r.top - vs.top, right: r.right - vs.left, bottom: r.bottom - vs.top }).collect();
        let ov = Ov { vs, w, h, kind, bright: make_dib(buf, w, h, 1.0), dim: make_dib(buf, w, h, 0.55), back: make_dib(buf, w, h, 1.0), sel: None, start: None, cur: POINT { x: -1, y: -1 }, hover: None, windows, bar: false, buttons: Vec::new(), done: false, result: None };
        OV.with(|o| *o.borrow_mut() = Some(ov));
        static REG: std::sync::Once = std::sync::Once::new();
        let cls = wz("LamhaOverlay");
        REG.call_once(|| {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(ov_proc), hInstance: hinst(), lpszClassName: cls.as_ptr(), hCursor: LoadCursorW(std::ptr::null_mut(), IDC_CROSS), ..std::mem::zeroed() };
            RegisterClassW(&wc);
        });
        let title = wz("Lamha capture");
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP, vs.left, vs.top, w, h, std::ptr::null_mut(), std::ptr::null_mut(), hinst(), std::ptr::null());
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd); SetFocus(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let done = OV.with(|o| o.borrow().as_ref().map(|v| v.done).unwrap_or(true));
            if done { break; }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 { break; }
            TranslateMessage(&msg); DispatchMessageW(&msg);
        }
        DestroyWindow(hwnd);
        let ov = OV.with(|o| o.borrow_mut().take());
        let ov = ov?;
        DeleteObject(ov.bright); DeleteObject(ov.dim); DeleteObject(ov.back);
        ov.result.map(|(r, a)| (RECT { left: r.left + vs.left, top: r.top + vs.top, right: r.right + vs.left, bottom: r.bottom + vs.top }, a))
    }
}

fn norm(a: POINT, b: POINT) -> RECT { RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x) + 1, bottom: a.y.max(b.y) + 1 } }
fn inside(r: &RECT, p: POINT) -> bool { p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }

unsafe fn finish(o: &mut Ov, action: Option<Action>) {
    if let (Some(a), Some(s)) = (action, o.sel) { o.result = Some((s, a)); }
    o.done = true;
}
unsafe fn layout_bar(o: &mut Ov) {
    let Some(s) = o.sel else { return };
    let labels: &[(&str, Option<Action>)] = &[("Edit", Some(Action::Edit)), ("Save", Some(Action::Save)), ("Copy", Some(Action::Copy)), ("Scroll", Some(Action::Scroll)), ("Cancel", None)];
    let (bw, bh, gap) = (84, 34, 4);
    let total = labels.len() as i32 * (bw + gap) - gap;
    let mut x = (s.right - total).max(4).min(o.w - total - 4);
    let mut y = s.bottom + 8;
    if y + bh > o.h - 4 { y = s.top - bh - 8; }
    if y < 4 { y = s.bottom - bh - 8; x = (s.right - total - 8).max(4); }
    o.buttons = labels.iter().map(|(_, a)| { let r = RECT { left: x, top: y, right: x + bw, bottom: y + bh }; x += bw + gap; (r, *a) }).collect();
}

unsafe extern "system" fn ov_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
    let handled = OV.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else { return None };
        let Some(o) = g.as_mut() else { return None };
        match msg {
            WM_ERASEBKGND => Some(1),
            WM_PAINT => { paint(h, o); Some(0) }
            WM_SETCURSOR => { SetCursor(LoadCursorW(std::ptr::null_mut(), if o.bar && o.buttons.iter().any(|(r, _)| inside(r, o.cur)) { IDC_HAND } else { IDC_CROSS })); Some(1) }
            WM_LBUTTONDOWN => {
                if o.bar { if let Some((_, a)) = o.buttons.iter().find(|(r, _)| inside(r, pt)).cloned() { finish(o, a); return Some(0); } }
                o.start = Some(pt); o.bar = false; o.sel = None;
                SetCapture(h); InvalidateRect(h, std::ptr::null(), 0); Some(0)
            }
            WM_MOUSEMOVE => {
                o.cur = pt;
                if let Some(s) = o.start { if (pt.x - s.x).abs() > 3 || (pt.y - s.y).abs() > 3 { o.sel = Some(norm(s, pt)); } }
                else if !o.bar { o.hover = o.windows.iter().find(|r| inside(r, pt)).copied(); }
                InvalidateRect(h, std::ptr::null(), 0); Some(0)
            }
            WM_LBUTTONUP => {
                let started = o.start.take();
                if started.is_none() { return Some(0); }
                if o.sel.is_none() {
                    // a click: the window under the mouse, or the whole monitor
                    o.sel = o.hover.or_else(|| { let m = monitor_at(POINT { x: pt.x + o.vs.left, y: pt.y + o.vs.top }); Some(RECT { left: m.left - o.vs.left, top: m.top - o.vs.top, right: m.right - o.vs.left, bottom: m.bottom - o.vs.top }) });
                }
                if let Some(s) = &mut o.sel { s.left = s.left.max(0); s.top = s.top.max(0); s.right = s.right.min(o.w); s.bottom = s.bottom.min(o.h); }
                match o.kind {
                    CaptureKind::Window => finish(o, Some(default_action())),
                    CaptureKind::Scroll => finish(o, Some(Action::Scroll)),
                    _ => { if SHARED.get().unwrap().settings.lock().unwrap().cap_bar { o.bar = true; layout_bar(o); } else { finish(o, Some(Action::Default)); } }
                }
                InvalidateRect(h, std::ptr::null(), 0); Some(0)
            }
            WM_LBUTTONDBLCLK => { if o.sel.is_some() { finish(o, Some(default_action())); } Some(0) }
            WM_RBUTTONDOWN => { finish(o, None); Some(0) }
            WM_KEYDOWN => {
                let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
                match wp as u16 {
                    VK_ESCAPE => finish(o, None),
                    VK_RETURN => {
                        if o.sel.is_none() { let m = monitor_at(POINT { x: o.cur.x + o.vs.left, y: o.cur.y + o.vs.top }); o.sel = Some(RECT { left: m.left - o.vs.left, top: m.top - o.vs.top, right: m.right - o.vs.left, bottom: m.bottom - o.vs.top }); }
                        finish(o, Some(default_action()))
                    }
                    k if ctrl && k == b'C' as u16 => finish(o, Some(Action::Copy)),
                    k if ctrl && k == b'S' as u16 => finish(o, Some(Action::Save)),
                    _ => {}
                }
                Some(0)
            }
            _ => None,
        }
    });
    match msg {
        WM_LBUTTONUP | WM_RBUTTONDOWN => { ReleaseCapture(); }
        _ => {}
    }
    handled.unwrap_or_else(|| DefWindowProcW(h, msg, wp, lp))
}

unsafe fn paint(h: HWND, o: &mut Ov) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(h, &mut ps);
    let mem = CreateCompatibleDC(hdc);
    let old_back = SelectObject(mem, o.back);
    let src = CreateCompatibleDC(hdc);
    let old_src = SelectObject(src, o.dim);
    BitBlt(mem, 0, 0, o.w, o.h, src, 0, 0, SRCCOPY);
    SelectObject(src, o.bright);
    let blue = 0x00FF8B3D; // BGR of #3D8BFF
    let show = o.sel.or(if o.start.is_none() { o.hover } else { None });
    if let Some(s) = show {
        BitBlt(mem, s.left, s.top, s.right - s.left, s.bottom - s.top, src, s.left, s.top, SRCCOPY);
        let pen = CreatePen(PS_SOLID, 2, blue);
        let op = SelectObject(mem, pen); let ob = SelectObject(mem, GetStockObject(NULL_BRUSH));
        Rectangle(mem, s.left, s.top, s.right, s.bottom);
        SelectObject(mem, op); SelectObject(mem, ob); DeleteObject(pen);
        if o.sel.is_some() {
            let label = wz(&format!("{} x {}", s.right - s.left, s.bottom - s.top));
            let ly = if s.top > 26 { s.top - 24 } else { s.top + 4 };
            let br = CreateSolidBrush(0x00302620);
            let lr = RECT { left: s.left, top: ly, right: s.left + 110, bottom: ly + 20 };
            FillRect(mem, &lr, br); DeleteObject(br);
            SetBkMode(mem, TRANSPARENT as i32); SetTextColor(mem, 0x00FFFFFF);
            TextOutW(mem, s.left + 6, ly + 2, label.as_ptr(), label.len() as i32 - 1);
        }
    }
    if o.sel.is_none() && o.cur.x >= 0 {
        let pen = CreatePen(PS_DOT, 1, blue);
        let op = SelectObject(mem, pen);
        MoveToEx(mem, 0, o.cur.y, std::ptr::null_mut()); LineTo(mem, o.w, o.cur.y);
        MoveToEx(mem, o.cur.x, 0, std::ptr::null_mut()); LineTo(mem, o.cur.x, o.h);
        SelectObject(mem, op); DeleteObject(pen);
        // hint
        let hint = wz(match o.kind {
            CaptureKind::Window => tx("Click the window to capture   •   Esc to cancel"),
            CaptureKind::Scroll => tx("Select the part that scrolls (or click a window)   •   Esc to cancel"),
            _ => tx("Drag to select   •   Click a window   •   Enter = whole screen   •   Esc to cancel"),
        });
        let m = monitor_at(POINT { x: o.cur.x + o.vs.left, y: o.cur.y + o.vs.top });
        let cx = (m.left + m.right) / 2 - o.vs.left;
        let tr = RECT { left: cx - 360, top: m.top - o.vs.top + 14, right: cx + 360, bottom: m.top - o.vs.top + 46 };
        let br = CreateSolidBrush(0x00302620); FillRect(mem, &tr, br); DeleteObject(br);
        let hf = CreateFontW(-16, 0, 0, 0, 500, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wz("Segoe UI").as_ptr());
        let ohf = SelectObject(mem, hf);
        SetBkMode(mem, TRANSPARENT as i32); SetTextColor(mem, 0x00EEEEEE);
        let mut r2 = tr; DrawTextW(mem, hint.as_ptr(), -1, &mut r2, DT_CENTER | DT_VCENTER | DT_SINGLELINE | if crate::i18n::rtl() { DT_RTLREADING } else { 0 });
        SelectObject(mem, ohf); DeleteObject(hf);
    }
    if o.bar {
        let font = CreateFontW(-15, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wz("Segoe UI").as_ptr());
        let of = SelectObject(mem, font);
        for (i, (r, a)) in o.buttons.iter().enumerate() {
            let hot = inside(r, o.cur);
            let col = if i == 0 { 0x00F26D3D } else if hot { 0x00504640 } else { 0x00382F2B };
            let br = CreateSolidBrush(col); FillRect(mem, r, br); DeleteObject(br);
            SetBkMode(mem, TRANSPARENT as i32); SetTextColor(mem, 0x00FFFFFF);
            let t = wz(match a { Some(Action::Edit) => tx("Edit"), Some(Action::Save) => tx("Save"), Some(Action::Copy) => tx("Copy"), Some(Action::Scroll) => tx("Scroll"), Some(Action::SaveCopy) => tx("Save and copy"), Some(Action::Default) => tx("Edit"), None => tx("Cancel") });
            let mut rr = *r; DrawTextW(mem, t.as_ptr(), -1, &mut rr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        SelectObject(mem, of); DeleteObject(font);
    }
    BitBlt(hdc, 0, 0, o.w, o.h, mem, 0, 0, SRCCOPY);
    SelectObject(src, old_src); DeleteDC(src);
    SelectObject(mem, old_back); DeleteDC(mem);
    EndPaint(h, &ps);
}

// ------------------------------------------------------------------ printing
/// The printers Windows knows, and the default one
pub fn printers() -> (Vec<String>, Option<String>) {
    use windows_sys::Win32::Graphics::Printing::*;
    unsafe {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut need, mut count) = (0u32, 0u32);
        EnumPrintersW(flags, std::ptr::null(), 4, std::ptr::null_mut(), 0, &mut need, &mut count);
        let mut list = Vec::new();
        if need > 0 {
            let mut buf = vec![0u8; need as usize];
            if EnumPrintersW(flags, std::ptr::null(), 4, buf.as_mut_ptr(), need, &mut need, &mut count) != 0 {
                let items = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_4W, count as usize);
                for it in items { if !it.pPrinterName.is_null() { list.push(from_wide(it.pPrinterName)); } }
            }
        }
        let mut n = 0u32;
        GetDefaultPrinterW(std::ptr::null_mut(), &mut n);
        let def = if n > 0 { let mut b = vec![0u16; n as usize]; if GetDefaultPrinterW(b.as_mut_ptr(), &mut n) != 0 { Some(String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)])) } else { None } } else { None };
        (list, def)
    }
}
unsafe fn from_wide(p: *const u16) -> String { let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf16_lossy(std::slice::from_raw_parts(p, n)) }

/// The printer's own settings (DEVMODE), changed to our paper, direction, copies and colour.
/// `prompt` opens the printer's own settings window first.
unsafe fn printer_devmode(name: &str, s: &crate::print::PrintSettings, prompt: Option<HWND>, start: Option<&[u8]>) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Printing::*;
    let wn = wz(name);
    let mut hp: HANDLE = std::ptr::null_mut();
    if OpenPrinterW(wn.as_ptr(), &mut hp, std::ptr::null()) == 0 { return None; }
    let size = DocumentPropertiesW(std::ptr::null_mut(), hp, wn.as_ptr(), std::ptr::null_mut(), std::ptr::null(), 0);
    if size <= 0 { ClosePrinter(hp); return None; }
    let mut buf = vec![0u8; size as usize];
    let dm = buf.as_mut_ptr() as *mut DEVMODEW;
    DocumentPropertiesW(std::ptr::null_mut(), hp, wn.as_ptr(), dm, std::ptr::null(), DM_OUT_BUFFER);
    if let Some(prev) = start { if prev.len() == buf.len() { buf.copy_from_slice(prev); } }
    let d = &mut *dm;
    d.Anonymous1.Anonymous1.dmPaperSize = crate::print::PAPERS[s.paper.min(crate::print::PAPERS.len() - 1)].3;
    d.Anonymous1.Anonymous1.dmOrientation = if s.landscape { DMORIENT_LANDSCAPE as i16 } else { DMORIENT_PORTRAIT as i16 };
    d.Anonymous1.Anonymous1.dmCopies = s.copies.clamp(1, 999) as i16;
    d.dmFields |= DM_PAPERSIZE | DM_ORIENTATION | DM_COPIES;
    if s.gray { d.dmColor = DMCOLOR_MONOCHROME; d.dmFields |= DM_COLOR; }
    // 1 one side, 2 turning on the long edge (upright pages), 3 on the short edge; sideways pages swap them
    let long = if s.landscape { 3 } else { 2 }; let short = if s.landscape { 2 } else { 3 };
    d.dmDuplex = match s.duplex { 1 => long, 2 => short, _ => 1 };
    d.dmFields |= DM_DUPLEX;
    let mut out = buf.clone();
    let mode = DM_IN_BUFFER | DM_OUT_BUFFER | if prompt.is_some() { DM_IN_PROMPT } else { 0 };
    let r = DocumentPropertiesW(prompt.unwrap_or(std::ptr::null_mut()), hp, wn.as_ptr(), out.as_mut_ptr() as *mut DEVMODEW, buf.as_ptr() as *const DEVMODEW, mode);
    ClosePrinter(hp);
    // 1 is OK; with the window, 2 is Cancel
    if r == 1 { Some(out) } else if prompt.is_some() { None } else { Some(buf) }
}

/// Open the printer's own settings window (quality, paper tray and so on); returns its settings to print with
pub fn printer_settings_window(sh: &Shared, name: &str, s: &crate::print::PrintSettings, prev: Option<&[u8]>) -> Option<(Vec<u8>, bool, i16, u32)> {
    unsafe {
        let dm = printer_devmode(name, s, Some(editor(sh)), prev)?;
        let d = &*(dm.as_ptr() as *const DEVMODEW);
        let a = d.Anonymous1.Anonymous1;
        Some((dm.clone(), a.dmOrientation == DMORIENT_LANDSCAPE as i16, a.dmPaperSize, a.dmCopies.max(1) as u32))
    }
}

/// Print the pages: each image is (RGBA pixels, width, height, caption)
pub fn print_pages(name: &str, s: &crate::print::PrintSettings, devmode: Option<&[u8]>, pages: &[Vec<crate::print::Placed>], images: &[(Vec<u8>, u32, u32, String)], title: &str) -> Result<(), String> {
    use windows_sys::Win32::Storage::Xps::*;
    unsafe {
        let dm = printer_devmode(name, s, None, devmode).ok_or_else(|| crate::i18n::raw("This printer could not be opened").to_string())?;
        let wn = wz(name);
        let dc = CreateDCW(std::ptr::null(), wn.as_ptr(), std::ptr::null(), dm.as_ptr() as *const DEVMODEW);
        if dc.is_null() { return Err(crate::i18n::raw("This printer could not be opened").into()); }
        let dpi_x = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32; let dpi_y = GetDeviceCaps(dc, LOGPIXELSY as i32) as f32;
        let off_x = GetDeviceCaps(dc, PHYSICALOFFSETX as i32) as f32; let off_y = GetDeviceCaps(dc, PHYSICALOFFSETY as i32) as f32;
        let to_px = |x_mm: f32, y_mm: f32| ((x_mm / 25.4 * dpi_x - off_x).round() as i32, (y_mm / 25.4 * dpi_y - off_y).round() as i32);
        let wt = wz(title);
        let doc = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: wt.as_ptr(), lpszOutput: std::ptr::null(), lpszDatatype: std::ptr::null(), fwType: 0 };
        if StartDocW(dc, &doc) <= 0 { DeleteDC(dc); return Err(crate::i18n::raw("The printer did not accept the job").into()); }
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        let font_h = (3.2 / 25.4 * dpi_y) as i32;
        let face = wz("Segoe UI");
        let font = CreateFontW(-font_h, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
        let mut ok = true;
        for (page_i, page) in pages.iter().enumerate() {
            if StartPage(dc) <= 0 { ok = false; break; }
            for pl in page {
                let Some((px, iw, ih, cap)) = images.get(pl.image) else { continue };
                // the source part, in pixels
                let sx = (pl.src.min.x * *iw as f32).round() as i32; let sy = (pl.src.min.y * *ih as f32).round() as i32;
                let sw = ((pl.src.width() * *iw as f32).round() as i32).max(1); let sh = ((pl.src.height() * *ih as f32).round() as i32).max(1);
                let (x0, y0) = to_px(pl.dest.min.x, pl.dest.min.y); let (x1, y1) = to_px(pl.dest.max.x, pl.dest.max.y);
                // Windows wants bottom-up rows of blue, green, red on white
                let mut bgr = vec![0u8; (*iw * *ih * 4) as usize];
                for (i, c) in px.chunks_exact(4).enumerate() {
                    let a = c[3] as u32;
                    let mix = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
                    let (r, g, b) = (mix(c[0]), mix(c[1]), mix(c[2]));
                    let (r, g, b) = if s.gray { let y = ((r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000) as u8; (y, y, y) } else { (r, g, b) };
                    bgr[i * 4] = b; bgr[i * 4 + 1] = g; bgr[i * 4 + 2] = r;
                }
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = *iw as i32; bi.bmiHeader.biHeight = -(*ih as i32);
                bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
                // with a top-down picture, the source y counts from the top
                StretchDIBits(dc, x0, y0, (x1 - x0).max(1), (y1 - y0).max(1), sx, *ih as i32 - sy - sh, sw, sh, bgr.as_ptr() as *const c_void, &bi, DIB_RGB_COLORS, SRCCOPY);
                if s.captions && s.size != crate::print::SizeMode::Poster && !cap.is_empty() {
                    let old = SelectObject(dc, font);
                    SetBkMode(dc, TRANSPARENT as i32);
                    let (cx0, _) = to_px(pl.cell.min.x, 0.0); let (cx1, cy1) = to_px(pl.cell.max.x, pl.cell.max.y);
                    let mut r = RECT { left: cx0, top: cy1 - (5.5 / 25.4 * dpi_y) as i32, right: cx1, bottom: cy1 };
                    let mut t: Vec<u16> = cap.encode_utf16().collect();
                    DrawTextW(dc, t.as_mut_ptr(), t.len() as i32, &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
                    SelectObject(dc, old);
                }
                if s.cut_lines {
                    let pen = CreatePen(PS_DOT, 0, 0x00999999);
                    let old = SelectObject(dc, pen);
                    let (a0, b0) = to_px(pl.cell.min.x, pl.cell.min.y); let (a1, b1) = to_px(pl.cell.max.x, pl.cell.max.y);
                    MoveToEx(dc, a0, b0, std::ptr::null_mut()); LineTo(dc, a1, b0); LineTo(dc, a1, b1); LineTo(dc, a0, b1); LineTo(dc, a0, b0);
                    SelectObject(dc, old); DeleteObject(pen);
                }
            }
            if s.header_footer {
                let old = SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
                let (pw, ph) = s.page_mm();
                let m = s.margin_mm.clamp(0.0, pw.min(ph) / 3.0);
                let line = |t: &str, y_mm: f32, flags: u32| {
                    let (x0, y0) = to_px(m, y_mm); let (x1, y1) = to_px(pw - m, y_mm + 5.0);
                    let mut r = RECT { left: x0, top: y0, right: x1, bottom: y1 };
                    let mut w: Vec<u16> = t.encode_utf16().collect();
                    DrawTextW(dc, w.as_mut_ptr(), w.len() as i32, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
                };
                line(title, m, DT_LEFT);
                line(&crate::platform::stamp()[..10], m, DT_RIGHT);
                let pn = crate::i18n::raw("Page {} of {}").replacen("{}", &(page_i + 1).to_string(), 1).replacen("{}", &pages.len().to_string(), 1);
                line(&pn, ph - m - 5.0, DT_CENTER);
                SelectObject(dc, old);
            }
            if EndPage(dc) <= 0 { ok = false; break; }
        }
        DeleteObject(font);
        if ok { EndDoc(dc); } else { AbortDoc(dc); }
        DeleteDC(dc);
        if ok { Ok(()) } else { Err(crate::i18n::raw("Printing stopped").into()) }
    }
}

/// Run by the update helper: wait for the old copy (process `pid`) to close, then delete its file
pub fn remove_old(path: &str, pid: &str) -> i32 {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
    let path = std::path::PathBuf::from(path);
    // only ever this one file
    if !path.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("Lamha.old.exe")).unwrap_or(false) { return 2; }
    unsafe {
        if let Some(pid) = pid.parse::<u32>().ok().filter(|p| *p != 0) {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !h.is_null() { WaitForSingleObject(h, 120_000); CloseHandle(h); }
        }
    }
    for _ in 0..90 {
        if std::fs::remove_file(&path).is_ok() || !path.exists() { return 0; }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    1
}

/// Is the program with this process number still running?
pub fn process_running(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    if pid == 0 { return false; }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return false; }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        ok && code == 259 // STILL_ACTIVE
    }
}
/// Memory this copy uses (bytes)
pub fn memory_used() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) != 0 { Some(c.PagefileUsage as u64) } else { None }
    }
}
/// Memory still free on this PC (bytes)
pub fn memory_free() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 { Some(m.ullAvailPhys) } else { None }
    }
}

/// This thread gives way to everything else (work in the background, like the size estimate)
pub fn low_priority() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST); }
}

/// True while the editor window is hidden next to the clock or minimised
pub fn editor_hidden(s: &Shared) -> bool {
    let h = editor(s);
    unsafe { h.is_null() || IsWindowVisible(h) == 0 || IsIconic(h) != 0 }
}
/// Processor time this program has used so far, in 100-nanosecond steps
pub fn process_cpu() -> u64 {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    unsafe {
        let mut t: [FILETIME; 4] = std::mem::zeroed();
        if GetProcessTimes(GetCurrentProcess(), &mut t[0], &mut t[1], &mut t[2], &mut t[3]) == 0 { return 0; }
        let v = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        v(&t[2]) + v(&t[3])
    }
}
/// Each thread of this program: its number, name and processor time so far
pub fn thread_cpu() -> Vec<(u32, String, u64)> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
    use windows_sys::Win32::System::Threading::{GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE { return out; }
        // GetThreadDescription is missing before Windows 10: looked up by name
        let k = wz("kernel32.dll");
        let kh = GetModuleHandleW(k.as_ptr());
        let gtd = if kh.is_null() { None } else { windows_sys::Win32::System::LibraryLoader::GetProcAddress(kh, b"GetThreadDescription\0".as_ptr()) };
        type Gtd = unsafe extern "system" fn(HANDLE, *mut *mut u16) -> i32;
        let gtd: Option<Gtd> = gtd.map(|f| std::mem::transmute(f));
        let me = std::process::id();
        let mut e: THREADENTRY32 = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        if Thread32First(snap, &mut e) != 0 {
            loop {
                if e.th32OwnerProcessID == me {
                    let h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, e.th32ThreadID);
                    if !h.is_null() {
                        let mut t: [FILETIME; 4] = std::mem::zeroed();
                        let v = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                        let cpu = if GetThreadTimes(h, &mut t[0], &mut t[1], &mut t[2], &mut t[3]) != 0 { v(&t[2]) + v(&t[3]) } else { 0 };
                        let mut name = String::new();
                        if let Some(f) = gtd {
                            let mut p: *mut u16 = std::ptr::null_mut();
                            if f(h, &mut p) >= 0 && !p.is_null() { let mut n = 0; while *p.add(n) != 0 { n += 1; } name = String::from_utf16_lossy(std::slice::from_raw_parts(p, n)); windows_sys::Win32::Foundation::LocalFree(p as _); }
                        }
                        CloseHandle(h);
                        out.push((e.th32ThreadID, name, cpu));
                    }
                }
                if Thread32Next(snap, &mut e) == 0 { break; }
            }
        }
        CloseHandle(snap);
    }
    out
}
