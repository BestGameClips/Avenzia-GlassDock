#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
fn main() {
    unsafe { desktop::run() }
}
#[cfg(not(windows))]
fn main() {
    println!("Windows 10/11 x64 requis")
}

#[derive(Default, Debug, PartialEq)]
struct Settings {
    native: bool,
    light: bool,
    opaque: bool,
    small: bool,
    auto: bool,
    top: bool,
    wide: bool,
    still: bool,
    pins: Vec<String>,
    display: u8,
    welcomed: bool,
    flat: bool,
    private: bool,
}
impl Settings {
    fn encode(&self) -> String {
        let mut s = String::from("AD3 ");
        for flag in [
            self.native,
            self.light,
            self.opaque,
            self.small,
            self.auto,
            self.top,
            self.wide,
            self.still,
            self.flat,
            self.private,
        ] {
            s.push(if flag { '1' } else { '0' })
        }
        s.push_str(&format!(" {} {}", self.display, u8::from(self.welcomed)));
        for pin in &self.pins {
            s.push('\n');
            s.push_str(pin)
        }
        s
    }
    fn parse(s: &str) -> Option<Self> {
        let mut lines = s.lines();
        let mut header = lines.next()?.split_ascii_whitespace();
        let kind = header.next()?;
        let flags = header.next()?.as_bytes();
        let (display, welcomed) = match kind {
            "AD1" => (0, true),
            "AD2" | "AD3" => (
                header.next()?.parse().ok()?,
                match header.next()? {
                    "0" => false,
                    "1" => true,
                    _ => return None,
                },
            ),
            _ => return None,
        };
        if header.next().is_some() {
            return None;
        }
        if flags.len() != (if kind == "AD3" { 10 } else { 8 })
            || flags.iter().any(|b| !matches!(b, b'0' | b'1'))
        {
            return None;
        }
        let f = |i: usize| flags[i] == b'1';
        Some(Self {
            native: f(0),
            light: f(1),
            opaque: f(2),
            small: f(3),
            auto: f(4),
            top: f(5),
            wide: f(6),
            still: f(7),
            flat: kind == "AD3" && f(8),
            private: kind == "AD3" && f(9),
            display,
            welcomed,
            pins: lines
                .filter(|s| valid_pin(s))
                .take(24)
                .map(String::from)
                .collect(),
        })
    }
}
fn valid_pin(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1..3] == *b":\\"
        && !s.contains(['\n', '\r', '\0'])
        && matches!(
            s.rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "exe" | "lnk"
        )
}
fn can_hide(native: bool, guard: bool, hotkey: bool, smoke: bool) -> bool {
    !native && guard && hotkey && !smoke
}
fn capacity(width: i32, cell: i32) -> usize {
    ((width - 20) / cell - 5).clamp(0, 40) as usize
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fail_open() {
        for m in 0..16 {
            assert_eq!(
                can_hide(m & 1 != 0, m & 2 != 0, m & 4 != 0, m & 8 != 0),
                m == 6
            )
        }
    }
    #[test]
    fn persistence() {
        let a = Settings {
            native: true,
            top: true,
            flat: true,
            private: true,
            display: 2,
            welcomed: true,
            auto: true,
            pins: vec![r"C:\École\Test.LNK".into()],
            ..Default::default()
        };
        assert_eq!(Settings::parse(&a.encode()), Some(a))
    }
    #[test]
    fn migrates_existing_configuration() {
        let old = Settings::parse("AD2 10100000 2 1").unwrap();
        assert!(old.native && old.opaque && old.welcomed && old.display == 2);
        assert!(!old.flat && !old.private);
        let s = Settings::parse("AD1 10000000\nC:\\Test.exe").unwrap();
        assert!(s.native && s.welcomed);
        assert_eq!(s.display, 0);
        assert_eq!(s.pins, [r"C:\Test.exe"]);
    }
    #[test]
    fn corrupted() {
        for s in ["", "AD1 0000", "AD1 0000xx11", "AD2 00000000"] {
            assert!(Settings::parse(s).is_none())
        }
    }
    #[test]
    fn local_only() {
        for s in ["https://a.exe", r"\\server\app.exe", "a.exe", r"C:\x.cmd"] {
            assert!(!valid_pin(s))
        }
    }
    #[test]
    fn bounds() {
        for w in 300..9000 {
            assert!((capacity(w, 60) as i32 + 4) * 60 <= w)
        }
    }
}
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.trim().split('.');
    let mut v = [0; 3];
    for item in &mut v {
        let part = parts.next()?;
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *item = part.parse().ok()?;
    }
    if parts.next().is_some() {
        None
    } else {
        Some(v)
    }
}
#[test]
fn check_updates() {
    assert!(version("0.10.0\r\n") > version("0.2.0"));
    for bad in [
        "1.0",
        "1.2.3.4",
        "0.1.1.exe",
        "https://example.org",
        "1.2.-1",
    ] {
        assert_eq!(version(bad), None);
    }
}
