use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::config::State;
use crate::timer::{self, Countdown, Phase, Stopwatch};

// Times are CLOCK_BOOTTIME milliseconds.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Snapshot {
    pid: u32,
    phase: String,
    duration: u64,
    total: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<u64>,
    watch: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    watch_since: Option<u64>,
}

fn path() -> PathBuf {
    glib::user_runtime_dir().join("reloj").join("status.toml")
}

fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}

pub fn encode(cd: &Countdown, sw: &Stopwatch) -> String {
    let (phase, end, left) = match cd.phase() {
        Phase::Idle => ("idle", None, None),
        Phase::Running { end } => ("running", Some(ms(end)), None),
        Phase::Paused { left } => ("paused", None, Some(ms(left))),
        Phase::Done => ("done", None, None),
    };
    let (banked, since) = sw.parts();
    let snap = Snapshot {
        pid: std::process::id(),
        phase: phase.into(),
        duration: ms(cd.duration),
        total: ms(cd.total()),
        end,
        left,
        watch: ms(banked),
        watch_since: since.map(ms),
    };
    toml::to_string(&snap).unwrap_or_default()
}

fn decode(text: &str) -> Option<(u32, Countdown, Stopwatch)> {
    let s: Snapshot = toml::from_str(text).ok()?;
    let d = Duration::from_millis;
    let phase = match s.phase.as_str() {
        "idle" => Phase::Idle,
        "running" => Phase::Running { end: d(s.end?) },
        "paused" => Phase::Paused { left: d(s.left?) },
        "done" => Phase::Done,
        _ => return None,
    };
    let cd = Countdown::restore(d(s.duration), d(s.total), phase);
    Some((s.pid, cd, Stopwatch::restore(d(s.watch), s.watch_since.map(d))))
}

pub fn publish(text: &str) {
    let path = path();
    let tmp = path.with_extension("toml.tmp");
    let result = (|| {
        fs::create_dir_all(path.parent().expect("status path has a parent"))?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)
    })();
    if let Err(e) = result {
        eprintln!("reloj: writing {}: {e}", path.display());
    }
}

pub fn withdraw() {
    let _ = fs::remove_file(path());
}

// A crashed clock leaves its file behind, and its pid may be reused.
fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim_end() == "reloj")
}

fn read() -> (Countdown, Stopwatch) {
    let live = fs::read_to_string(path()).ok().and_then(|t| decode(&t)).filter(|(pid, ..)| alive(*pid));
    match live {
        Some((_, cd, sw)) => (cd, sw),
        None => {
            let secs = State::load().timer.clamp(1, timer::MAX.as_secs());
            (Countdown::new(Duration::from_secs(secs)), Stopwatch::default())
        }
    }
}

pub fn waybar(now: Duration) -> String {
    let (cd, sw) = read();
    render(cd, &sw, now)
}

pub fn follow() {
    let dir = path().parent().expect("status path has a parent").to_path_buf();
    let _ = fs::create_dir_all(&dir);
    let watch = Watch::new(&dir);
    let mut last = String::new();
    loop {
        let now = timer::now();
        let (cd, sw) = read();
        let line = render(cd.clone(), &sw, now);
        if line != last {
            if writeln!(std::io::stdout(), "{line}").is_err() {
                return;
            }
            last = line;
        }
        // Reparented to init: the bar is gone.
        if std::os::unix::process::parent_id() == 1 {
            return;
        }
        let wait = next_change(&cd, &sw, now).unwrap_or(Duration::from_secs(60));
        match &watch {
            Some(w) => w.wait(wait + Duration::from_millis(2)),
            None => std::thread::sleep(wait.min(Duration::from_secs(1)) + Duration::from_millis(2)),
        }
    }
}

fn next_change(cd: &Countdown, sw: &Stopwatch, now: Duration) -> Option<Duration> {
    let watch = sw.is_running().then(|| Duration::from_millis(1000 - (sw.elapsed(now).as_millis() % 1000) as u64));
    match (cd.next_change(now), watch) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

struct Watch(i32);

impl Watch {
    fn new(dir: &std::path::Path) -> Option<Self> {
        let dir = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()).ok()?;
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if fd < 0 {
            return None;
        }
        let mask = libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_DELETE;
        if unsafe { libc::inotify_add_watch(fd, dir.as_ptr(), mask) } < 0 {
            unsafe { libc::close(fd) };
            return None;
        }
        Some(Self(fd))
    }

    fn wait(&self, timeout: Duration) {
        let mut pfd = libc::pollfd { fd: self.0, events: libc::POLLIN, revents: 0 };
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        if unsafe { libc::poll(&mut pfd, 1, ms) } > 0 {
            let mut buf = [0u8; 4096];
            while unsafe { libc::read(self.0, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
    }
}

fn render(mut cd: Countdown, sw: &Stopwatch, now: Duration) -> String {
    cd.poll(now);
    let (alt, text, class, tooltip) = if cd.is_active() {
        let left = timer::format_countdown(cd.remaining(now));
        let of = timer::format_countdown(cd.total());
        match cd.phase() {
            Phase::Running { .. } => ("timer", left.clone(), "running", format!("Timer: {left} left of {of}")),
            Phase::Paused { .. } => ("timer", left.clone(), "paused", format!("Timer paused: {left} left of {of}")),
            _ => ("timer", left, "done", format!("Timer finished ({of})")),
        }
    } else if sw.is_active() {
        let e = timer::format_elapsed(sw.elapsed(now));
        match sw.is_running() {
            true => ("stopwatch", e.clone(), "running", format!("Stopwatch: {e}")),
            false => ("stopwatch", e.clone(), "paused", format!("Stopwatch paused: {e}")),
        }
    } else {
        let set = timer::format_countdown(cd.duration);
        ("timer", set.clone(), "idle", format!("Timer: {set}"))
    };
    format!(r#"{{"text":"{text}","alt":"{alt}","class":"{class}","tooltip":"{tooltip}"}}"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn snapshot_round_trips() {
        let mut cd = Countdown::new(s(300));
        cd.toggle(s(1000));
        cd.adjust(60, s(1010));
        let mut sw = Stopwatch::default();
        sw.toggle(s(1005));
        let (pid, back, watch) = decode(&encode(&cd, &sw)).unwrap();
        assert_eq!(pid, std::process::id());
        assert_eq!(back.phase(), cd.phase());
        assert_eq!(back.total(), cd.total());
        assert_eq!(back.duration, cd.duration);
        assert_eq!(watch.parts(), sw.parts());
    }

    #[test]
    fn next_change_follows_what_is_counting() {
        let mut cd = Countdown::new(s(60));
        let mut sw = Stopwatch::default();
        assert_eq!(next_change(&cd, &sw, s(0)), None);
        sw.toggle(Duration::from_millis(300));
        assert_eq!(next_change(&cd, &sw, s(1)), Some(Duration::from_millis(300)));
        cd.toggle(Duration::from_millis(100));
        assert_eq!(next_change(&cd, &sw, s(1)), Some(Duration::from_millis(100)));
    }

    #[test]
    fn rejects_broken_snapshots() {
        assert!(decode("phase = \"running\"").is_none());
        assert!(decode("phase = \"sideways\"").is_none());
        assert!(decode("not toml").is_none());
    }

    #[test]
    fn renders_each_state() {
        let idle = render(Countdown::new(s(1500)), &Stopwatch::default(), s(0));
        assert!(idle.contains(r#""text":"25:00""#) && idle.contains(r#""class":"idle""#));

        let mut cd = Countdown::new(s(1500));
        cd.toggle(s(0));
        let running = render(cd.clone(), &Stopwatch::default(), s(60));
        assert!(running.contains(r#""text":"24:00""#) && running.contains(r#""class":"running""#));
        let done = render(cd, &Stopwatch::default(), s(1500));
        assert!(done.contains(r#""class":"done""#));

        let mut sw = Stopwatch::default();
        sw.toggle(s(0));
        sw.toggle(s(75));
        let watch = render(Countdown::new(s(60)), &sw, s(100));
        assert!(watch.contains(r#""alt":"stopwatch""#) && watch.contains(r#""text":"01:15""#) && watch.contains("paused"));
    }
}
