//! An ini edited in place: every line the launcher does not set stays as it
//! was (comments, unknown keys, order, line endings), so a file round-trips
//! byte for byte. Lookups follow the old launcher's reader: trimmed
//! `key = value` lines, `#`/`;` lines are comments, keys before any `[section]`
//! belong to the section "".

pub struct Ini {
    /// Without their '\n'; a CRLF file keeps the '\r' on each line.
    lines: Vec<String>,
    final_newline: bool,
    crlf: bool,
    /// Not UTF-8 (an ANSI hand edit): one char per byte, so untouched lines go back as they were.
    latin1: bool,
}

enum Line<'a> {
    Section(&'a str),
    Key(&'a str, &'a str),
    Other,
}

fn classify(raw: &str) -> Line<'_> {
    let line = raw.trim();
    if line.starts_with('[') {
        let inner = &line[1..];
        return Line::Section(inner.split(']').next().unwrap_or("").trim());
    }
    if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
        return Line::Other;
    }
    match line.split_once('=') {
        Some((k, v)) => Line::Key(k.trim(), v.trim()),
        None => Line::Other,
    }
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let final_newline = text.ends_with('\n');
        let body = text.strip_suffix('\n').unwrap_or(text);
        let lines: Vec<String> = if text.is_empty() { Vec::new() } else { body.split('\n').map(str::to_owned).collect() };
        let crlf = lines.first().is_some_and(|l| l.ends_with('\r'));
        Ini { lines, final_newline: final_newline || text.is_empty(), crlf, latin1: false }
    }

    /// The file's bytes: UTF-8, or else read one char per byte (see `latin1`).
    pub fn from_bytes(bytes: &[u8]) -> Ini {
        match std::str::from_utf8(bytes) {
            Ok(text) => Ini::parse(text),
            Err(_) => Ini { latin1: true, ..Ini::parse(&bytes.iter().map(|&b| char::from(b)).collect::<String>()) },
        }
    }

    /// What to write: the same encoding the file came in.
    pub fn bytes(&self) -> Vec<u8> {
        let text = self.text();
        if !self.latin1 {
            return text.into_bytes();
        }
        // shortcut: in an ANSI file a new value's letter past U+00FF becomes '?'; the UI only sets ASCII values today
        text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect()
    }

    /// A missing file reads as empty.
    pub fn load(path: &std::path::Path) -> std::io::Result<Ini> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Ini::from_bytes(&bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Ini::parse("")),
            Err(e) => Err(e),
        }
    }

    pub fn text(&self) -> String {
        let mut out = self.lines.join("\n");
        if self.final_newline && !self.lines.is_empty() {
            out.push('\n');
        }
        out
    }

    /// Line ranges of every section with this name, in file order.
    fn sections(&self, name: &str) -> Vec<std::ops::Range<usize>> {
        let mut out = Vec::new();
        let mut start = if name.is_empty() { Some(0) } else { None };
        for (i, raw) in self.lines.iter().enumerate() {
            if let Line::Section(s) = classify(raw) {
                if let Some(a) = start.take() {
                    out.push(a..i);
                }
                if s == name {
                    start = Some(i + 1);
                }
            }
        }
        if let Some(a) = start {
            out.push(a..self.lines.len());
        }
        out
    }

    fn find(&self, sec: &str, key: &str) -> Option<usize> {
        self.sections(sec)
            .into_iter()
            .flatten()
            .find(|&i| matches!(classify(&self.lines[i]), Line::Key(k, _) if k == key))
    }

    pub fn get(&self, sec: &str, key: &str) -> Option<&str> {
        self.find(sec, key).map(|i| match classify(&self.lines[i]) {
            Line::Key(_, v) => v,
            _ => unreachable!(),
        })
    }

    /// The number at the start of the value, like C's atoi; `def` when absent.
    pub fn get_int(&self, sec: &str, key: &str, def: i64) -> i64 {
        match self.get(sec, key) {
            Some(v) if !v.is_empty() => atoi(v),
            _ => def,
        }
    }

    fn line(&self, text: String) -> String {
        if self.crlf { text + "\r" } else { text }
    }

    pub fn set(&mut self, sec: &str, key: &str, value: &str) {
        // a pasted value never adds lines
        let value = value.split(['\r', '\n']).next().unwrap_or("");
        let new = self.line(format!("{key} = {value}"));
        if let Some(i) = self.find(sec, key) {
            if self.lines[i] != new && classify(&self.lines[i]).value() != Some(value) {
                self.lines[i] = new;
            }
            return;
        }
        if let Some(range) = self.sections(sec).into_iter().next() {
            // after the section's last non-blank line
            let at = range.clone().rev().find(|&i| !self.lines[i].trim().is_empty()).map_or(range.start, |i| i + 1);
            self.lines.insert(at, new);
            return;
        }
        if self.lines.last().is_some_and(|l| !l.trim().is_empty()) {
            let blank = self.line(String::new());
            self.lines.push(blank);
        }
        let head = self.line(format!("[{sec}]"));
        let blank = self.line(String::new());
        self.lines.extend([head, new, blank]);
        self.final_newline = true;
    }

    /// Removes the first section with this name, its header and its lines.
    pub fn remove_section(&mut self, sec: &str) {
        if let Some(range) = self.sections(sec).into_iter().next() {
            let start = if sec.is_empty() { range.start } else { range.start - 1 };
            self.lines.drain(start..range.end);
        }
    }
}

impl Line<'_> {
    fn value(&self) -> Option<&str> {
        match self {
            Line::Key(_, v) => Some(v),
            _ => None,
        }
    }
}

/// C's atoi: optional sign and the digits that follow; 0 when there are none.
pub fn atoi(s: &str) -> i64 {
    let s = s.trim_start();
    let (neg, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).fold(0i64, |n, d| n.saturating_mul(10).saturating_add((d - b'0') as i64));
    if neg { -n } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_and_same_value_round_trip_byte_for_byte() {
        for text in ["# head\n\n[a]\nx = 1\ny=2 \n\n[b]\nz = 3\n\n", "[a]\r\nx = 1\r\n", "k = v", ""] {
            let mut ini = Ini::parse(text);
            assert_eq!(ini.text(), text);
            if let Some(v) = ini.get("a", "x").map(str::to_owned) {
                ini.set("a", "x", &v);
                assert_eq!(ini.text(), text);
            }
        }
        // y=2 has the same value: left as written
        let mut ini = Ini::parse("[a]\ny=2 \n");
        ini.set("a", "y", "2");
        assert_eq!(ini.text(), "[a]\ny=2 \n");
    }

    #[test]
    fn set_add_and_remove() {
        let mut ini = Ini::parse("# c\n[a]\nx = 1\n\n[gameplay]\nq = 1\n\n[b]\nz = 3\n");
        ini.set("a", "x", "5");
        ini.set("a", "new", "n");
        ini.set("c", "k", "v");
        ini.remove_section("gameplay");
        assert_eq!(ini.text(), "# c\n[a]\nx = 5\nnew = n\n\n[b]\nz = 3\n\n[c]\nk = v\n\n");
        let mut crlf = Ini::parse("[a]\r\nx = 1\r\n");
        crlf.set("a", "y", "2");
        assert_eq!(crlf.text(), "[a]\r\nx = 1\r\ny = 2\r\n");
        let mut root = Ini::parse("; note\nenabled = 0\n");
        root.set("", "enabled", "1");
        root.set("", "user", "me");
        assert_eq!(root.text(), "; note\nenabled = 1\nuser = me\n");
        assert_eq!((atoi(" -12x"), atoi("x"), Ini::parse("[s]\nn = 7 # c\n").get_int("s", "n", 3)), (-12, 0, 7));
    }

    #[test]
    fn ansi_file_and_pasted_value() {
        // an ANSI hand edit (0xE9 = é in cp1252): the untouched line keeps its byte
        let ansi = b"[paths]\nscreenshots = C:\\Jos\xe9\nx = 1\n";
        let mut ini = Ini::from_bytes(ansi);
        assert_eq!(ini.bytes(), ansi);
        ini.set("paths", "x", "2\r\nextra = 3");
        assert_eq!(ini.bytes(), b"[paths]\nscreenshots = C:\\Jos\xe9\nx = 2\n");
    }
}
