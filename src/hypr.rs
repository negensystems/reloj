use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

// Dragging by the surface's own pointer events overshoots, so ask Hyprland.
pub fn cursor() -> Option<(f64, f64)> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let dir = env::var("XDG_RUNTIME_DIR").ok()?;
    let mut sock = UnixStream::connect(format!("{dir}/hypr/{sig}/.socket.sock")).ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(50))).ok()?;
    sock.write_all(b"j/cursorpos").ok()?;
    let mut reply = String::new();
    sock.read_to_string(&mut reply).ok()?;
    Some((field(&reply, "x")?, field(&reply, "y")?))
}

fn field(json: &str, key: &str) -> Option<f64> {
    let at = json.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::field;

    #[test]
    fn reads_cursorpos_reply() {
        let reply = "{\n    \"x\": 1203,\n    \"y\": -40\n}";
        assert_eq!(field(reply, "x"), Some(1203.0));
        assert_eq!(field(reply, "y"), Some(-40.0));
        assert_eq!(field(reply, "z"), None);
    }
}
