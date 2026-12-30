use std::fs;
use std::path::PathBuf;

use gtk::glib;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub fn top(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::TopRight)
    }

    pub fn left(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::BottomLeft)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layer {
    #[default]
    Top,
    Overlay,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub hour24: bool,
    pub seconds: bool,
    pub date: String,
    pub corner: Corner,
    pub layer: Layer,
    pub monitor: String,
    pub presets: Vec<u64>,
    pub sound: String,
    pub notify: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hour24: true,
            seconds: true,
            date: "%a %d %b".into(),
            corner: Corner::default(),
            layer: Layer::default(),
            monitor: String::new(),
            presets: vec![5, 10, 25, 45],
            sound: "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga".into(),
            notify: true,
        }
    }
}

pub fn config_dir() -> PathBuf {
    glib::user_config_dir().join("reloj")
}

impl Config {
    pub fn load() -> Self {
        let path = config_dir().join("config.toml");
        let Ok(text) = fs::read_to_string(&path) else { return Self::default() };
        match Self::parse(&text) {
            Ok(mut c) => {
                c.presets.retain(|&m| (1..=5999).contains(&m));
                c.presets.truncate(6);
                c
            }
            Err(e) => {
                eprintln!("reloj: {}: {e}", path.display());
                Self::default()
            }
        }
    }

    fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub x: i32,
    pub y: i32,
    pub timer: u64,
    pub pinned: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { x: 24, y: 16, timer: 25 * 60, pinned: false }
    }
}

fn state_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".local/state"));
    base.join("reloj").join("state.toml")
}

impl State {
    pub fn load() -> Self {
        fs::read_to_string(state_path())
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = state_path();
        let tmp = path.with_extension("toml.tmp");
        let result = (|| {
            fs::create_dir_all(path.parent().expect("state path has a parent"))?;
            fs::write(&tmp, toml::to_string(self).map_err(std::io::Error::other)?)?;
            fs::rename(&tmp, &path)
        })();
        if let Err(e) = result {
            eprintln!("reloj: saving {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_config_is_default() {
        let c = Config::parse("").unwrap();
        assert!(c.hour24);
        assert_eq!(c.corner, Corner::TopRight);
        assert_eq!(c.presets, vec![5, 10, 25, 45]);
    }

    #[test]
    fn reads_values() {
        let c = Config::parse("hour24 = false\ncorner = \"bottom-left\"\nlayer = \"overlay\"\npresets = [1, 2]\nsound = \"\"").unwrap();
        assert!(!c.hour24);
        assert_eq!(c.corner, Corner::BottomLeft);
        assert_eq!(c.layer, Layer::Overlay);
        assert_eq!(c.presets, vec![1, 2]);
        assert!(c.sound.is_empty());
    }

    #[test]
    fn example_matches_defaults() {
        let c = Config::parse(include_str!("../config.example.toml")).unwrap();
        let d = Config::default();
        assert_eq!(format!("{c:?}"), format!("{d:?}"));
    }

    #[test]
    fn rejects_typos() {
        assert!(Config::parse("hour_24 = false").is_err());
        assert!(Config::parse("corner = \"middle\"").is_err());
    }

    #[test]
    fn state_round_trips() {
        let s = State { x: 3, y: -1, timer: 90, pinned: true };
        assert_eq!(toml::from_str::<State>(&toml::to_string(&s).unwrap()).unwrap(), s);
        let old = toml::from_str::<State>("x = 5").unwrap();
        assert_eq!((old.timer, old.pinned), (1500, false));
    }
}
