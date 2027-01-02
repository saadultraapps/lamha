//! A table of problems (errors.csv next to lamha.log), so that crashes can be looked into later.
//!
//! Three kinds of entry: a program error (a Rust panic), a crash that Windows reports (an exception),
//! and "closed unexpectedly": a mark file is kept while Lamha runs and removed when it closes normally,
//! so a copy that was ended by running out of memory, by Task Manager or by a power cut is noticed at the
//! next start. Each entry keeps what Lamha had open then, which usually shows what made it heavy.
use std::path::PathBuf;
use std::sync::Mutex;

pub fn dir() -> PathBuf { crate::log_path().parent().map(|p| p.to_path_buf()).unwrap_or_else(std::env::temp_dir) }
pub fn table_path() -> PathBuf { dir().join("errors.csv") }
fn mark_path() -> PathBuf { dir().join("running.txt") }

/// What was open, kept up to date while Lamha runs
#[derive(Clone, Default, PartialEq)]
pub struct State { pub images: usize, pub biggest: (u32, u32), pub pixels: u64, pub doing: String }
static STATE: Mutex<Option<(State, u64, std::time::Instant)>> = Mutex::new(None);

fn csv(s: &str) -> String { format!("\"{}\"", s.replace('"', "\"\"").replace(['\r', '\n'], " ")) }
fn describe(s: &State, mem_mb: u64) -> [String; 3] {
    [
        s.images.to_string(),
        if s.biggest.0 > 0 { format!("{} x {} ({:.0} MP)", s.biggest.0, s.biggest.1, s.biggest.0 as f64 * s.biggest.1 as f64 / 1e6) } else { String::new() },
        if mem_mb > 0 { mem_mb.to_string() } else { String::new() },
    ]
}

/// Add one row to the table
pub fn add(what: &str, details: &str) {
    let (st, mem) = STATE.lock().ok().and_then(|g| g.as_ref().map(|(s, m, _)| (s.clone(), *m))).unwrap_or_default();
    let mem = memory_mb().unwrap_or(mem);
    add_row(&crate::platform::stamp(), what, details, &st, mem);
}
fn add_row(time: &str, what: &str, details: &str, st: &State, mem: u64) {
    use std::io::Write;
    let p = table_path();
    let _ = std::fs::create_dir_all(dir());
    let new = !p.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        // the mark at the start lets Excel read Arabic correctly
        if new { let _ = write!(f, "\u{feff}Time,Version,Windows,What happened,Details,Open images,Biggest image,Memory (MB),Doing\r\n"); }
        let d = describe(st, mem);
        let _ = write!(f, "{},{},{},{},{},{},{},{},{}\r\n", csv(time), csv(crate::update::VERSION_LABEL), csv(&crate::platform::os_version()), csv(what), csv(details), d[0], csv(&d[1]), d[2], csv(&st.doing));
    }
}
/// How many problems the table holds
pub fn count() -> usize { std::fs::read_to_string(table_path()).map(|t| t.lines().filter(|l| !l.trim().is_empty()).count().saturating_sub(1)).unwrap_or(0) }
pub fn clear() { let _ = std::fs::remove_file(table_path()); }

/// At start: note a copy that did not close normally last time (true then), and set the mark for this one
pub fn start() -> bool {
    let mut found = false;
    if let Ok(t) = std::fs::read_to_string(mark_path()) {
        let mut it = t.lines();
        let pid: u32 = it.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        // a copy that is still running (for example the one being replaced by an update) is not a crash
        if pid != std::process::id() && !crate::platform::process_running(pid) {
            let field = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
            let st = State {
                images: field("images=").parse().unwrap_or(0),
                biggest: { let b = field("biggest="); let mut p = b.split('x'); (p.next().and_then(|v| v.parse().ok()).unwrap_or(0), p.next().and_then(|v| v.parse().ok()).unwrap_or(0)) },
                pixels: field("pixels=").parse().unwrap_or(0),
                doing: field("doing="),
            };
            let mem: u64 = field("memory=").parse().unwrap_or(0);
            let when = field("time=");
            add_row(&when, "Closed unexpectedly", "Lamha stopped without closing normally: it may have run out of memory, crashed, or been ended from Task Manager or by shutting down Windows.", &st, mem);
            found = true;
        }
    }
    write_mark(&State::default(), memory_mb().unwrap_or(0));
    if let Ok(mut g) = STATE.lock() { *g = Some((State::default(), 0, std::time::Instant::now())); }
    found
}
/// Lamha closed normally
pub fn clean_exit() { let _ = std::fs::remove_file(mark_path()); }

fn write_mark(s: &State, mem: u64) {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(mark_path(), format!("{}\r\ntime={}\r\nimages={}\r\nbiggest={}x{}\r\npixels={}\r\nmemory={}\r\ndoing={}\r\n", std::process::id(), crate::platform::stamp(), s.images, s.biggest.0, s.biggest.1, s.pixels, mem, s.doing.replace(['\r', '\n'], " ")));
}
/// Keep the mark up to date: at once when what is open changes, and every few seconds for the memory in use
pub fn set_state(mut s: State) {
    let Ok(mut g) = STATE.lock() else { return };
    let Some((old, mem, at)) = g.as_mut() else { return };
    if s.doing.is_empty() { s.doing = old.doing.clone(); }
    let changed = *old != s;
    if !changed && at.elapsed() < std::time::Duration::from_secs(5) { return; }
    let m = memory_mb().unwrap_or(0);
    if changed || m.abs_diff(*mem) >= 64 { write_mark(&s, m); *mem = m; }
    *old = s; *at = std::time::Instant::now();
}
/// What Lamha is doing now (kept with the state)
pub fn doing(what: &str) {
    let s = STATE.lock().ok().and_then(|g| g.as_ref().map(|(s, _, _)| s.clone()));
    if let Some(mut s) = s { s.doing = what.to_string(); set_state(s); }
}

/// Memory this copy uses now, in MB
pub fn memory_mb() -> Option<u64> {
    #[cfg(windows)]
    { crate::win::memory_used().map(|b| b / 1_048_576) }
    #[cfg(not(windows))]
    { std::fs::read_to_string("/proc/self/statm").ok().and_then(|t| t.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok())).map(|pages| pages * 4096 / 1_048_576) }
}
/// Memory still free on this PC, in MB
pub fn free_mb() -> Option<u64> {
    #[cfg(windows)]
    { crate::win::memory_free().map(|b| b / 1_048_576) }
    #[cfg(not(windows))]
    { std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemAvailable:")).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())).map(|kb| kb / 1024) }
}

/// A readable name for a Windows crash code
pub fn code_name(code: u32) -> &'static str {
    match code {
        0xC0000005 => "memory access error",
        0xC0000017 | 0xE06D7363 => "out of memory or a library error",
        0xC00000FD => "stack overflow",
        0xC0000409 => "stopped itself (often when memory runs out)",
        0xC000001D => "illegal instruction",
        0xC0000094 | 0xC0000095 => "arithmetic error",
        0x80000003 => "breakpoint",
        _ => "crash",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_quoted_rows() {
        assert_eq!(super::csv("a \"b\", c\nd"), "\"a \"\"b\"\", c d\"");
    }
}

/// Frames drawn so far (the editor counts them), and the last reasons it gave for drawing again
pub static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static WANT_CAUSES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static CAUSES: Mutex<String> = Mutex::new(String::new());

/// Watches how much processor time Lamha uses. When it stays busy with nothing to do, it writes which
/// part of it is busy into lamha.log and the problem log, so the cause can be found on that PC.
#[cfg(windows)]
pub fn start_watch(hidden: impl Fn() -> bool + Send + 'static) {
    use std::sync::atomic::Ordering;
    let _ = std::thread::Builder::new().name("watch".into()).spawn(move || {
        let step = std::time::Duration::from_secs(10);
        let mut last_cpu = crate::win::process_cpu();
        let mut last_threads = crate::win::thread_cpu();
        let mut last_frames = FRAMES.load(Ordering::Relaxed);
        let mut busy_runs = 0u32;
        let mut last_row: Option<std::time::Instant> = None;
        loop {
            std::thread::sleep(step);
            let cpu = crate::win::process_cpu();
            let frames = FRAMES.load(Ordering::Relaxed);
            // share of one processor core over the last 10 seconds
            let pct = (cpu.saturating_sub(last_cpu)) as f64 / (step.as_nanos() as f64 / 100.0) * 100.0;
            let threads = crate::win::thread_cpu();
            if pct > 20.0 { busy_runs += 1; WANT_CAUSES.store(true, Ordering::Relaxed); } else { busy_runs = 0; }
            if busy_runs >= 2 {
                let mut busy: Vec<(String, f64)> = threads.iter().filter_map(|(id, name, t)| {
                    let before = last_threads.iter().find(|(i, _, _)| i == id).map(|x| x.2).unwrap_or(0);
                    let p = t.saturating_sub(before) as f64 / (step.as_nanos() as f64 / 100.0) * 100.0;
                    (p >= 5.0).then(|| (if name.is_empty() { format!("thread {}", id) } else { format!("{} ({})", name, id) }, p))
                }).collect();
                busy.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                let list = busy.iter().map(|(n, p)| format!("{} {:.0}%", n, p)).collect::<Vec<_>>().join(", ");
                let causes = CAUSES.lock().map(|c| c.clone()).unwrap_or_default();
                let line = format!("busy: {:.0}% of one core, {} frames in 10 s, window {}, threads: {}, last reasons to draw: {}", pct, frames.saturating_sub(last_frames), if hidden() { "hidden" } else { "shown" }, list, causes);
                crate::log(&line);
                if last_row.map(|t| t.elapsed() > std::time::Duration::from_secs(600)).unwrap_or(true) {
                    add("High processor use", &line);
                    last_row = Some(std::time::Instant::now());
                }
                busy_runs = 0;
            }
            last_cpu = cpu; last_threads = threads; last_frames = frames;
        }
    });
}
