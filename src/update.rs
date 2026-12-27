//! Checking GitHub for a newer release, and replacing the program with it.
use crate::platform::Shared;
use std::path::PathBuf;
use std::sync::Arc;

pub const REPO: &str = "saadultraapps/lamha";
/// Recent releases. Each build looks only at its own kind: tags like v2.9.2 for Windows 10 and 11, win7-v2.9.2 for Windows 7.
pub const API_LIST: &str = "https://api.github.com/repos/saadultraapps/lamha/releases?per_page=30";
pub const PAGE: &str = "https://github.com/saadultraapps/lamha/releases";
pub const WIN7: bool = cfg!(feature = "win7");
#[cfg(feature = "win7")]
pub const VERSION_LABEL: &str = concat!(env!("CARGO_PKG_VERSION"), "-win7");
#[cfg(not(feature = "win7"))]
pub const VERSION_LABEL: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
pub struct Release { pub version: String, pub notes: String, pub page: String, pub exe_url: String, pub exe_size: u64, pub sha256: Option<String> }

#[derive(Clone, Debug, PartialEq)]
pub enum UpState { Idle, Checking { manual: bool }, UpToDate, Available(Release), Downloading { done: u64, total: u64 }, Restarting, Failed(String) }

/// "2.10.0" is newer than "2.9.1"; a leading "v" and any "-beta" part are ignored
pub fn newer(remote: &str, local: &str) -> bool {
    let parts = |s: &str| -> Vec<u64> { s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.trim().parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(remote), parts(local));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    false
}

/// The newest release of this build's own kind, from GitHub's list of releases
pub fn pick_release(json: &str, win7: bool) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.as_array()?.iter().filter_map(|r| parse_one(r, win7)).fold(None, |best: Option<Release>, r| match &best { Some(b) if !newer(&r.version, &b.version) => best, _ => Some(r) })
}
/// One release, if it is of this build's kind. The program itself is the portable exe.
fn parse_one(v: &serde_json::Value, win7: bool) -> Option<Release> {
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) { return None; }
    let tag = v["tag_name"].as_str()?.to_string();
    let t = tag.to_lowercase();
    let ver = if win7 { t.strip_prefix("win7-")?.to_string() } else { if t.contains("win7") { return None; } t.clone() };
    let ver = ver.trim_start_matches('v');
    if !ver.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) { return None; }
    let assets = v["assets"].as_array()?;
    let exe = assets.iter().find(|a| { let n = a["name"].as_str().unwrap_or("").to_lowercase(); n.ends_with(".exe") && n.contains("portable") && n.contains("win7") == win7 })?;
    let url = exe["browser_download_url"].as_str()?.to_string();
    // only from GitHub itself
    if !url.starts_with(&format!("https://github.com/{}/releases/download/", REPO)) { return None; }
    let sha256 = exe["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|s| s.to_lowercase());
    let notes: String = v["body"].as_str().unwrap_or("").chars().take(700).collect();
    Some(Release { version: ver.to_string(), notes, page: v["html_url"].as_str().unwrap_or(PAGE).to_string(), exe_url: url, exe_size: exe["size"].as_u64().unwrap_or(0), sha256 })
}

pub fn set(sh: &Shared, st: UpState) {
    *sh.update.lock().unwrap() = st;
    if let Some(c) = sh.ctx.get() { c.request_repaint(); }
}
pub fn state(sh: &Shared) -> UpState { sh.update.lock().unwrap().clone() }

/// Look for a newer release in the background. `manual` means the person pressed the button.
pub fn check(sh: &Arc<Shared>, manual: bool) {
    if matches!(state(sh), UpState::Checking { .. } | UpState::Downloading { .. } | UpState::Restarting) { return; }
    set(sh, UpState::Checking { manual });
    let sh = sh.clone();
    std::thread::spawn(move || {
        let res = crate::platform::http_get(API_LIST, &mut |_, _| {});
        let st = match res {
            Err(e) => UpState::Failed(e),
            Ok(body) => match pick_release(&String::from_utf8_lossy(&body), WIN7) {
                Some(r) if newer(&r.version, env!("CARGO_PKG_VERSION")) => UpState::Available(r),
                Some(_) => UpState::UpToDate,
                None => UpState::Failed(crate::i18n::raw("No release with a program file was found on GitHub").into()),
            },
        };
        let skipped = sh.settings.lock().unwrap().skip_version.clone();
        let show = match &st { UpState::Available(r) => manual || r.version != skipped, _ => manual };
        // an automatic check that finds nothing stays quiet
        if !manual && !matches!(st, UpState::Available(_)) { set(&sh, UpState::Idle); return; }
        if let UpState::Available(r) = &st { if !manual && r.version == skipped { set(&sh, UpState::Idle); return; } }
        set(&sh, st.clone());
        if show { sh.update_prompt.store(true, std::sync::atomic::Ordering::SeqCst); }
        if let (UpState::Available(r), false) = (&st, manual) { crate::platform::update_balloon(&r.version); }
    });
}

/// Download the new program next to this one, check it, then swap the files and restart
pub fn install(sh: &Arc<Shared>, r: Release) {
    set(sh, UpState::Downloading { done: 0, total: r.exe_size });
    let sh = sh.clone();
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("no folder")?.to_path_buf();
            let mut last = std::time::Instant::now();
            let data = crate::platform::http_get(&r.exe_url, &mut |done, total| {
                if last.elapsed().as_millis() > 120 { last = std::time::Instant::now(); set(&sh, UpState::Downloading { done, total: if total > 0 { total } else { r.exe_size } }); }
            })?;
            if r.exe_size > 0 && data.len() as u64 != r.exe_size { return Err(crate::i18n::raw("The download was incomplete").into()); }
            if data.len() < 1_000_000 || &data[..2] != b"MZ" { return Err(crate::i18n::raw("The downloaded file is not a Windows program").into()); }
            if let Some(want) = &r.sha256 { if &sha256_hex(&data) != want { return Err(crate::i18n::raw("The downloaded file does not match the release").into()); } }
            // Program Files cannot be written without permission: keep the download in the temp folder and let an elevated copy swap it in
            let new = if needs_admin() { std::env::temp_dir().join("Lamha.new.exe") } else { dir.join("Lamha.new.exe") };
            std::fs::write(&new, &data).map_err(|e| format!("{}: {}", crate::i18n::raw("Could not write the new version"), e))?;
            set(&sh, UpState::Restarting);
            crate::platform::swap_and_restart(&exe, &new, &r.version)?;
            sh.quit.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(c) = sh.ctx.get() { c.request_repaint(); }
            Ok(())
        })();
        if let Err(e) = res { set(&sh, UpState::Failed(e)); }
    });
}

/// The program's folder cannot be written by this user (an install in Program Files)
pub fn needs_admin() -> bool {
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) else { return false };
    let probe = dir.join(".lamha-write-test");
    match std::fs::write(&probe, b"x") { Ok(_) => { let _ = std::fs::remove_file(&probe); false } Err(_) => true }
}

/// Remove what an earlier update left next to the program
pub fn cleanup() {
    let _ = std::fs::remove_file(std::env::temp_dir().join("Lamha.new.exe"));
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        for n in ["Lamha.old.exe", "Lamha.new.exe"] { let p: PathBuf = dir.join(n); if p.exists() { let _ = std::fs::remove_file(p); } }
    }
}

// ------------------------------------------------------------------ SHA-256, to compare with the digest GitHub lists
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]); }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 { h[i] = h[i].wrapping_add(v[i]); }
    }
    h.iter().map(|x| format!("{:08x}", x)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_and_release() {
        assert!(newer("v2.9.0", "2.8.1"));
        assert!(newer("2.10.0", "2.9.9"));
        assert!(!newer("v2.8.1", "2.8.1"));
        assert!(!newer("2.8.0", "2.8.1"));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let rel = |tag: &str, file: &str| format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"body":"x","html_url":"https://github.com/saadultraapps/lamha/releases/tag/{tag}",
          "assets":[{{"name":"Lamha-Setup.exe","size":1,"browser_download_url":"https://github.com/saadultraapps/lamha/releases/download/{tag}/Lamha-Setup.exe"}},
                    {{"name":"{file}","size":5000000,"digest":"sha256:ABC","browser_download_url":"https://github.com/saadultraapps/lamha/releases/download/{tag}/{file}"}}]}}"#);
        let list = format!("[{},{},{}]", rel("win7-v2.9.4", "Lamha-Win7-Portable-2.9.4.exe"), rel("v2.9.3", "Lamha-Portable-2.9.3.exe"), rel("v2.9.2", "Lamha-Portable-2.9.2.exe"));
        // each build sees only its own kind, whichever is newest
        let r = pick_release(&list, false).unwrap();
        assert_eq!((r.version.as_str(), r.exe_size, r.sha256.as_deref()), ("2.9.3", 5000000, Some("abc")));
        assert!(r.exe_url.ends_with("Lamha-Portable-2.9.3.exe"));
        let r = pick_release(&list, true).unwrap();
        assert_eq!(r.version, "2.9.4");
        assert!(r.exe_url.ends_with("Lamha-Win7-Portable-2.9.4.exe"));
        assert!(pick_release(&format!("[{}]", rel("v2.9.3", "Lamha-Portable-2.9.3.exe")), true).is_none());
        // a file from anywhere else is refused
        assert!(pick_release(&list.replace("https://github.com/saadultraapps/lamha/releases/download/v2.9.3/Lamha-Portable", "https://evil.example/Lamha-Portable"), false).map(|r| r.version) == Some("2.9.2".into()));
    }
}
#[cfg(test)]
mod live {
    /// cargo test --release live_release -- --ignored : reads the real latest release and checks its program file
    #[test]
    #[ignore]
    fn live_release() {
        let body = crate::platform::http_get(super::API_LIST, &mut |_, _| {}).unwrap();
        let r = super::pick_release(&String::from_utf8_lossy(&body), false).expect("release");
        eprintln!("latest {} newer than 2.8.0: {}", r.version, super::newer(&r.version, "2.8.0"));
        let data = crate::platform::http_get(&r.exe_url, &mut |_, _| {}).unwrap();
        assert_eq!(data.len() as u64, r.exe_size);
        assert_eq!(&data[..2], b"MZ");
        assert_eq!(Some(super::sha256_hex(&data)), r.sha256);
        eprintln!("downloaded {} bytes, sha256 matches", data.len());
    }
}
