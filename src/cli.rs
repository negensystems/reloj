use std::time::Duration;

use crate::timer::parse_duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Start,
    Show,
    Hide,
    Toggle,
    Panel,
    Pin,
    Timer(Option<Duration>),
    TimerAdjust(i64),
    TimerReset,
    Stopwatch,
    StopwatchReset,
    Status { follow: bool },
    Quit,
}

pub enum Parsed {
    Run(Command),
    Print(String),
    Fail(String),
}

pub const USAGE: &str = "\
reloj - a clock with a countdown timer and a stopwatch

Usage:
  reloj                   show the clock, starting it if needed
  reloj start             run in the background; the clock appears only if pinned
  reloj toggle            show or hide the clock
  reloj show | hide
  reloj panel             open or close the timer panel
  reloj pin               keep the clock on screen, or stop keeping it there
  reloj timer DURATION    start a countdown: 25m, 90s, 1h30m, 10:00, 25
  reloj timer +1m | -1m   add or remove time
  reloj timer             start or pause the countdown
  reloj timer reset
  reloj stopwatch         start or pause the stopwatch
  reloj stopwatch reset
  reloj status            print the timer as JSON for a waybar module
  reloj status --follow   keep printing a line whenever it changes
  reloj quit

Config: ~/.config/reloj/config.toml and ~/.config/reloj/style.css";

pub fn parse(args: &[String]) -> Parsed {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let cmd = match words.as_slice() {
        [] | ["show"] => Command::Show,
        ["start"] => Command::Start,
        ["hide"] => Command::Hide,
        ["toggle"] => Command::Toggle,
        ["panel"] => Command::Panel,
        ["pin"] => Command::Pin,
        ["timer"] => Command::Timer(None),
        ["timer", "reset"] => Command::TimerReset,
        ["timer", rest @ ..] => {
            let text = rest.join(" ");
            let (sign, amount) = match text.strip_prefix('+') {
                Some(r) => (1, r),
                None => match text.strip_prefix('-') {
                    Some(r) => (-1, r),
                    None => (0, text.as_str()),
                },
            };
            match parse_duration(amount) {
                Some(d) if sign == 0 => Command::Timer(Some(d)),
                Some(d) => Command::TimerAdjust(sign * d.as_secs() as i64),
                None => return Parsed::Fail(format!("reloj: not a duration: {text}")),
            }
        }
        ["stopwatch"] => Command::Stopwatch,
        ["stopwatch", "reset"] => Command::StopwatchReset,
        ["status"] => Command::Status { follow: false },
        ["status", "--follow"] => Command::Status { follow: true },
        ["quit"] => Command::Quit,
        ["help" | "-h" | "--help"] => return Parsed::Print(USAGE.to_string()),
        ["version" | "-V" | "--version"] => {
            return Parsed::Print(format!("reloj {}", env!("CARGO_PKG_VERSION")));
        }
        _ => return Parsed::Fail(format!("reloj: unknown command: {}\n\n{USAGE}", words.join(" "))),
    };
    Parsed::Run(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Option<Command> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        match parse(&args) {
            Parsed::Run(c) => Some(c),
            _ => None,
        }
    }

    #[test]
    fn parses_commands() {
        assert_eq!(run(&[]), Some(Command::Show));
        assert_eq!(run(&["start"]), Some(Command::Start));
        assert_eq!(run(&["pin"]), Some(Command::Pin));
        assert_eq!(run(&["status"]), Some(Command::Status { follow: false }));
        assert_eq!(run(&["status", "--follow"]), Some(Command::Status { follow: true }));
        assert_eq!(run(&["toggle"]), Some(Command::Toggle));
        assert_eq!(run(&["timer"]), Some(Command::Timer(None)));
        assert_eq!(run(&["timer", "25m"]), Some(Command::Timer(Some(Duration::from_secs(1500)))));
        assert_eq!(run(&["timer", "1h", "30m"]), Some(Command::Timer(Some(Duration::from_secs(5400)))));
        assert_eq!(run(&["timer", "reset"]), Some(Command::TimerReset));
        assert_eq!(run(&["stopwatch", "reset"]), Some(Command::StopwatchReset));
    }

    #[test]
    fn parses_adjustments() {
        assert_eq!(run(&["timer", "+1m"]), Some(Command::TimerAdjust(60)));
        assert_eq!(run(&["timer", "-90s"]), Some(Command::TimerAdjust(-90)));
        assert_eq!(run(&["timer", "+5"]), Some(Command::TimerAdjust(300)));
        assert_eq!(run(&["timer", "+"]), None);
        assert_eq!(run(&["timer", "+-1m"]), None);
    }

    #[test]
    fn rejects_unknown() {
        assert_eq!(run(&["timer", "soon"]), None);
        assert_eq!(run(&["dance"]), None);
        assert!(matches!(parse(&["--help".to_string()]), Parsed::Print(_)));
    }
}
