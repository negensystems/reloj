use std::time::Duration;

// CLOCK_BOOTTIME keeps counting through suspend.
pub fn now() -> Duration {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

pub const MAX: Duration = Duration::from_secs(100 * 3600 - 1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Running { end: Duration },
    Paused { left: Duration },
    Done,
}

#[derive(Clone, Debug)]
pub struct Countdown {
    pub duration: Duration,
    total: Duration,
    phase: Phase,
}

impl Countdown {
    pub fn new(duration: Duration) -> Self {
        Self { duration, total: duration, phase: Phase::Idle }
    }

    pub fn restore(duration: Duration, total: Duration, phase: Phase) -> Self {
        Self { duration, total, phase }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn total(&self) -> Duration {
        self.total
    }

    pub fn is_active(&self) -> bool {
        matches!(self.phase, Phase::Running { .. } | Phase::Paused { .. } | Phase::Done)
    }

    pub fn remaining(&self, now: Duration) -> Duration {
        match self.phase {
            Phase::Idle => self.duration,
            Phase::Running { end } => end.saturating_sub(now),
            Phase::Paused { left } => left,
            Phase::Done => Duration::ZERO,
        }
    }

    pub fn progress(&self, now: Duration) -> f64 {
        if self.total.is_zero() {
            return 0.0;
        }
        self.remaining(now).as_secs_f64() / self.total.as_secs_f64()
    }

    pub fn start_with(&mut self, duration: Duration, now: Duration) {
        self.duration = duration;
        self.total = duration;
        self.phase = Phase::Running { end: now + duration };
    }

    pub fn toggle(&mut self, now: Duration) {
        self.phase = match self.phase {
            Phase::Idle | Phase::Done => {
                self.total = self.duration;
                Phase::Running { end: now + self.duration }
            }
            Phase::Running { end } => Phase::Paused { left: end.saturating_sub(now) },
            Phase::Paused { left } => Phase::Running { end: now + left },
        };
    }

    pub fn reset(&mut self) {
        self.total = self.duration;
        self.phase = Phase::Idle;
    }

    // Ignores a change that would end the timer.
    pub fn adjust(&mut self, secs: i64, now: Duration) {
        if self.phase == Phase::Done {
            self.reset();
        }
        let left = self.remaining(now);
        let Some(next) = shift(left, secs) else { return };
        match self.phase {
            Phase::Idle => {
                self.duration = next;
                self.total = next;
            }
            Phase::Running { .. } => {
                self.phase = Phase::Running { end: now + next };
                self.total = shift(self.total, secs).unwrap_or(self.total).max(next);
            }
            Phase::Paused { .. } => {
                self.phase = Phase::Paused { left: next };
                self.total = shift(self.total, secs).unwrap_or(self.total).max(next);
            }
            Phase::Done => {}
        }
    }

    // True once, when the timer runs out.
    pub fn poll(&mut self, now: Duration) -> bool {
        if let Phase::Running { end } = self.phase
            && now >= end
        {
            self.phase = Phase::Done;
            return true;
        }
        false
    }

    pub fn acknowledge(&mut self) {
        if self.phase == Phase::Done {
            self.reset();
        }
    }

    pub fn next_change(&self, now: Duration) -> Option<Duration> {
        let Phase::Running { end } = self.phase else { return None };
        let left = end.saturating_sub(now);
        if left.is_zero() {
            return Some(Duration::ZERO);
        }
        let sub = left.as_nanos() % 1_000_000_000;
        Some(Duration::from_nanos(if sub == 0 { 1_000_000_000 } else { sub as u64 }))
    }
}

fn shift(d: Duration, secs: i64) -> Option<Duration> {
    let delta = Duration::from_secs(secs.unsigned_abs());
    let next = if secs >= 0 { d.checked_add(delta)?.min(MAX) } else { d.checked_sub(delta)? };
    (next >= Duration::from_secs(1)).then_some(next)
}

#[derive(Clone, Debug, Default)]
pub struct Stopwatch {
    banked: Duration,
    since: Option<Duration>,
}

impl Stopwatch {
    pub fn restore(banked: Duration, since: Option<Duration>) -> Self {
        Self { banked, since }
    }

    pub fn parts(&self) -> (Duration, Option<Duration>) {
        (self.banked, self.since)
    }

    pub fn elapsed(&self, now: Duration) -> Duration {
        self.banked + self.since.map_or(Duration::ZERO, |s| now.saturating_sub(s))
    }

    pub fn is_running(&self) -> bool {
        self.since.is_some()
    }

    pub fn is_active(&self) -> bool {
        self.since.is_some() || !self.banked.is_zero()
    }

    pub fn toggle(&mut self, now: Duration) {
        match self.since.take() {
            Some(s) => self.banked += now.saturating_sub(s),
            None => self.since = Some(now),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// Rounds up, so 00:00 means finished.
pub fn format_countdown(d: Duration) -> String {
    let secs = d.as_secs() + u64::from(d.subsec_nanos() > 0);
    clock(secs)
}

pub fn format_elapsed(d: Duration) -> String {
    clock(d.as_secs())
}

pub fn format_stopwatch(d: Duration) -> String {
    format!("{}.{}", clock(d.as_secs()), d.subsec_millis() / 100)
}

fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

// "25" (minutes), "90s", "1h30m", "10:00", "1:00:00"
pub fn parse_duration(input: &str) -> Option<Duration> {
    let s: String = input.trim().to_ascii_lowercase().split_whitespace().collect();
    if s.is_empty() {
        return None;
    }
    let secs = if s.contains(':') {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() > 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let nums: Vec<u64> = parts.iter().map(|p| p.parse().ok()).collect::<Option<_>>()?;
        if nums[1..].iter().any(|&n| n >= 60) {
            return None;
        }
        nums.iter().fold(0u64, |acc, &n| acc.saturating_mul(60).saturating_add(n))
    } else if s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse::<u64>().ok()?.checked_mul(60)?
    } else {
        let mut total = 0u64;
        let mut num = String::new();
        let mut last_unit = u64::MAX;
        for c in s.chars() {
            if c.is_ascii_digit() {
                num.push(c);
                continue;
            }
            let unit = match c {
                'h' => 3600,
                'm' => 60,
                's' => 1,
                _ => return None,
            };
            if num.is_empty() || unit >= last_unit {
                return None;
            }
            total = total.checked_add(num.parse::<u64>().ok()?.checked_mul(unit)?)?;
            num.clear();
            last_unit = unit;
        }
        if !num.is_empty() {
            return None;
        }
        total
    };
    let d = Duration::from_secs(secs);
    (secs > 0 && d <= MAX).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("25"), Some(s(1500)));
        assert_eq!(parse_duration("25m"), Some(s(1500)));
        assert_eq!(parse_duration("90s"), Some(s(90)));
        assert_eq!(parse_duration("1h30m"), Some(s(5400)));
        assert_eq!(parse_duration(" 1h 30m 5s "), Some(s(5405)));
        assert_eq!(parse_duration("1H"), Some(s(3600)));
        assert_eq!(parse_duration("10:00"), Some(s(600)));
        assert_eq!(parse_duration("1:00:00"), Some(s(3600)));
        assert_eq!(parse_duration("0:45"), Some(s(45)));
    }

    #[test]
    fn rejects_bad_durations() {
        for bad in ["", "0", "0m", "abc", "5x", "m", "30m1h", "1m1m", "10:60", "1:2:3:4", ":30", "5m3", "-5", "100h", "99999999999999999999"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
    }

    #[test]
    fn formats() {
        assert_eq!(format_countdown(s(1500)), "25:00");
        assert_eq!(format_countdown(Duration::from_millis(1_499_001)), "25:00");
        assert_eq!(format_countdown(Duration::from_millis(400)), "00:01");
        assert_eq!(format_countdown(Duration::ZERO), "00:00");
        assert_eq!(format_countdown(s(3661)), "1:01:01");
        assert_eq!(format_stopwatch(Duration::from_millis(65_432)), "01:05.4");
        assert_eq!(format_stopwatch(Duration::from_millis(3_600_050)), "1:00:00.0");
    }

    #[test]
    fn countdown_runs_pauses_and_finishes() {
        let mut t = Countdown::new(s(60));
        assert_eq!(t.remaining(s(0)), s(60));
        t.toggle(s(100));
        assert_eq!(t.remaining(s(110)), s(50));
        t.toggle(s(110));
        assert_eq!(t.phase(), Phase::Paused { left: s(50) });
        assert_eq!(t.remaining(s(500)), s(50));
        t.toggle(s(500));
        assert!(!t.poll(s(549)));
        assert!(t.poll(s(550)));
        assert!(!t.poll(s(551)));
        assert_eq!(t.phase(), Phase::Done);
        assert_eq!(t.remaining(s(551)), Duration::ZERO);
        t.acknowledge();
        assert_eq!(t.phase(), Phase::Idle);
        assert_eq!(t.remaining(s(600)), s(60));
    }

    #[test]
    fn toggle_after_done_restarts_full_duration() {
        let mut t = Countdown::new(s(10));
        t.toggle(s(0));
        t.poll(s(10));
        t.toggle(s(20));
        assert_eq!(t.remaining(s(20)), s(10));
    }

    #[test]
    fn adjust_changes_idle_duration() {
        let mut t = Countdown::new(s(300));
        t.adjust(60, s(0));
        assert_eq!(t.duration, s(360));
        t.adjust(-600, s(0));
        assert_eq!(t.duration, s(360));
        t.adjust(-359, s(0));
        assert_eq!(t.duration, s(1));
    }

    #[test]
    fn adjust_while_running_moves_the_end() {
        let mut t = Countdown::new(s(300));
        t.toggle(s(0));
        t.adjust(60, s(100));
        assert_eq!(t.remaining(s(100)), s(260));
        assert_eq!(t.progress(s(100)), 260.0 / 360.0);
        t.adjust(-60, s(100));
        assert_eq!(t.remaining(s(100)), s(200));
        t.adjust(-200, s(100));
        assert_eq!(t.remaining(s(100)), s(200));
        assert_eq!(t.duration, s(300));
    }

    #[test]
    fn adjust_while_paused() {
        let mut t = Countdown::new(s(300));
        t.toggle(s(0));
        t.toggle(s(250));
        t.adjust(60, s(999));
        assert_eq!(t.phase(), Phase::Paused { left: s(110) });
    }

    #[test]
    fn progress_never_exceeds_one_after_adding_time() {
        let mut t = Countdown::new(s(60));
        t.toggle(s(0));
        t.adjust(600, s(30));
        assert!(t.progress(s(30)) <= 1.0);
    }

    #[test]
    fn next_change_lands_on_second_boundaries() {
        let mut t = Countdown::new(s(10));
        assert_eq!(t.next_change(s(0)), None);
        t.toggle(Duration::from_millis(250));
        assert_eq!(t.next_change(Duration::from_millis(250)), Some(s(1)));
        assert_eq!(t.next_change(Duration::from_millis(900)), Some(Duration::from_millis(350)));
        assert_eq!(t.next_change(s(11)), Some(Duration::ZERO));
    }

    #[test]
    fn stopwatch_accumulates() {
        let mut w = Stopwatch::default();
        assert!(!w.is_active());
        w.toggle(s(10));
        assert_eq!(w.elapsed(s(15)), s(5));
        w.toggle(s(15));
        assert_eq!(w.elapsed(s(100)), s(5));
        w.toggle(s(100));
        assert_eq!(w.elapsed(s(102)), s(7));
        w.reset();
        assert_eq!(w.elapsed(s(200)), Duration::ZERO);
        assert!(!w.is_running());
    }
}
