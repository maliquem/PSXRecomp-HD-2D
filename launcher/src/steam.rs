//! Steam: the game as a non-Steam shortcut in the account that signed in
//! last (userdata\<id>\config\shortcuts.vdf, binary key/values), with art
//! from SteamGridDB in config\grid named after the shortcut's app id. Steam
//! rewrites the file when it closes, so it is closed first and opened again
//! after. Same files, names and ids as the old launchers' steam.cpp.

use crate::update::{self, Net};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SGDB: &str = "https://www.steamgriddb.com/api/v2";
/// SteamID64 of account 0: the userdata folder is the id minus this.
const ID64_BASE: u64 = 76_561_197_960_265_728;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    NotInstalled,
    NoAccount,
    /// shortcuts.vdf is not what it should be: left as it was.
    Unreadable,
    WriteList,
    WriteArt,
    DidNotClose,
    /// SteamGridDB: the key was refused.
    BadKey,
    NoGame(String),
    Net(Net),
    /// SteamGridDB answered something else.
    Answer,
}

#[derive(Clone, Debug, Default)]
pub struct Steam {
    pub root: PathBuf,
    /// userdata\<id>\config
    pub config: PathBuf,
    /// Its name as Steam shows it.
    pub account: String,
}

/// The art kinds Steam takes, in the grid file names' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtKind {
    Cover,
    Wide,
    Hero,
    Logo,
    Icon,
}

pub const ART_KINDS: [ArtKind; 5] = [ArtKind::Cover, ArtKind::Wide, ArtKind::Hero, ArtKind::Logo, ArtKind::Icon];

impl ArtKind {
    fn suffix(self) -> &'static str {
        match self {
            ArtKind::Cover => "p",
            ArtKind::Wide => "",
            ArtKind::Hero => "_hero",
            ArtKind::Logo => "_logo",
            ArtKind::Icon => "_icon",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Image {
    pub url: String,
    pub thumb: String,
    pub png: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Art {
    pub game: String,
    /// One list per ART_KINDS entry, at most 24 each.
    pub lists: [Vec<Image>; 5],
}

/// A picture to save beside the shortcut: its bytes and whether it is a png.
pub type Picture = (Vec<u8>, bool);

pub struct Shortcut {
    pub name: String,
    pub exe: PathBuf,
    pub start_dir: PathBuf,
    pub launch_options: String,
    pub art: [Option<Picture>; 5],
}

// ---- finding Steam ---------------------------------------------------------------------

/// Quoted strings and braces of a text VDF (loginusers.vdf).
fn vdf_tokens(t: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = t.chars();
    while let Some(c) = it.next() {
        match c {
            '{' | '}' => out.push(c.to_string()),
            '"' => {
                let mut s = String::new();
                while let Some(c) = it.next() {
                    match c {
                        '"' => break,
                        '\\' => s.extend(it.next()),
                        c => s.push(c),
                    }
                }
                out.push(s);
            }
            _ => {}
        }
    }
    out
}

/// The account that signed in last: (SteamID64, name).
fn last_account(loginusers: &str) -> Option<(u64, String)> {
    let tk = vdf_tokens(loginusers);
    let (mut depth, mut i) = (0, 0);
    let mut cur = String::new();
    let mut best: Option<(String, u64)> = None; // id, time (MAX: MostRecent)
    while i < tk.len() {
        match tk[i].as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            key if depth == 1 && tk.get(i + 1).is_some_and(|n| n == "{") => cur = key.to_owned(),
            key if depth == 2 && i + 1 < tk.len() => {
                let v = &tk[i + 1];
                match key.to_ascii_lowercase().as_str() {
                    "mostrecent" if v == "1" => best = Some((cur.clone(), u64::MAX)),
                    "timestamp" => {
                        let t: u64 = v.parse().unwrap_or(0);
                        if best.as_ref().is_none_or(|b| b.1 != u64::MAX && t > b.1) {
                            best = Some((cur.clone(), t));
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    let (id, _) = best?;
    let id64: u64 = id.parse().ok()?;
    Some((id64, account_name(&tk, &id)))
}

fn account_name(tk: &[String], id: &str) -> String {
    let Some(start) = tk.iter().position(|t| t == id) else { return String::new() };
    let mut name = String::new();
    let mut i = start + 2;
    while i + 1 < tk.len() && tk[i] != "}" {
        match tk[i].to_ascii_lowercase().as_str() {
            "personaname" => return tk[i + 1].clone(),
            "accountname" => name = tk[i + 1].clone(),
            _ => {}
        }
        i += 2;
    }
    name
}

/// Steam's folder (`root` in tests), the account that signed in last, or the
/// newest account folder.
pub fn find(root: Option<&Path>) -> Result<Steam, Error> {
    let root = match root {
        Some(r) => r.to_path_buf(),
        None => windows_registry::CURRENT_USER
            .open("Software\\Valve\\Steam")
            .and_then(|k| k.get_string("SteamPath"))
            .ok()
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(p.replace('/', "\\")))
            .unwrap_or_else(|| PathBuf::from("C:\\Program Files (x86)\\Steam")),
    };
    let userdata = root.join("userdata");
    if !userdata.is_dir() {
        return Err(Error::NotInstalled);
    }
    let mut steam = Steam { root: root.clone(), ..Default::default() };
    let last = fs::read(root.join("config\\loginusers.vdf")).ok().and_then(|b| last_account(&String::from_utf8_lossy(&b)));
    let mut user_dir = last.as_ref().filter(|(id, _)| *id > ID64_BASE).map(|(id, _)| userdata.join((id - ID64_BASE).to_string())).filter(|d| d.is_dir());
    if let Some((_, name)) = &last {
        steam.account = name.clone();
    }
    if user_dir.is_none() {
        steam.account.clear();
        let newest = |d: &Path| fs::metadata(d.join("config\\localconfig.vdf")).and_then(|m| m.modified()).ok();
        user_dir = fs::read_dir(&userdata)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n != "0" && n.bytes().all(|b| b.is_ascii_digit())))
            .max_by_key(|p| newest(p));
    }
    steam.config = user_dir.ok_or(Error::NoAccount)?.join("config");
    Ok(steam)
}

// ---- Steam running ---------------------------------------------------------------------

pub fn running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    // SAFETY: a snapshot walked with a sized entry, then closed.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok && !found {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            found = String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case("steam.exe");
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Asks Steam to close and waits until it is gone.
pub fn shutdown(s: &Steam, timeout: Duration) -> bool {
    if !running() {
        return true;
    }
    let _ = std::process::Command::new(s.root.join("steam.exe")).arg("-shutdown").current_dir(&s.root).spawn();
    let start = Instant::now();
    while start.elapsed() < timeout {
        std::thread::sleep(Duration::from_millis(250));
        if !running() {
            return true;
        }
    }
    false
}

pub fn start(s: &Steam) {
    let _ = std::process::Command::new(s.root.join("steam.exe")).current_dir(&s.root).spawn();
}

// ---- shortcuts.vdf ---------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct Node {
    /// 0 map, 1 string, 2 int32, 3 float, 7 uint64, 10 int64
    kind: u8,
    key: Vec<u8>,
    text: Vec<u8>,
    num: u64,
    kids: Vec<Node>,
}

impl Node {
    fn find(&mut self, key: &str) -> Option<&mut Node> {
        self.kids.iter_mut().find(|n| n.key.eq_ignore_ascii_case(key.as_bytes()))
    }
    fn get_text(&self, key: &str) -> Option<&[u8]> {
        self.kids.iter().find(|n| n.key.eq_ignore_ascii_case(key.as_bytes()) && n.kind == 1).map(|n| n.text.as_slice())
    }
    fn set(&mut self, key: &str, kind: u8, text: &str, num: u64) {
        if self.find(key).is_none() {
            self.kids.push(Node { key: key.as_bytes().to_vec(), ..Default::default() });
        }
        let n = self.find(key).unwrap();
        n.kind = kind;
        n.text = text.as_bytes().to_vec();
        n.num = num;
    }
    fn set_text(&mut self, key: &str, v: &str) {
        self.set(key, 1, v, 0);
    }
    fn set_int(&mut self, key: &str, v: u32) {
        self.set(key, 2, "", v as u64);
    }
}

fn parse_map(b: &[u8], p: &mut usize, map: &mut Node, depth: u32) -> bool {
    if depth > 16 {
        return false;
    }
    let zero = |p: usize| b[p..].iter().position(|&c| c == 0).map(|z| p + z);
    while *p < b.len() {
        let kind = b[*p];
        *p += 1;
        if kind == 8 {
            return true;
        }
        let Some(z) = zero(*p) else { return false };
        let mut n = Node { kind, key: b[*p..z].to_vec(), ..Default::default() };
        *p = z + 1;
        let mut le = |bytes: usize| -> Option<u64> {
            let s = b.get(*p..*p + bytes)?;
            *p += bytes;
            Some(s.iter().rev().fold(0, |v, &c| (v << 8) | c as u64))
        };
        match kind {
            0 => {
                if !parse_map(b, p, &mut n, depth + 1) {
                    return false;
                }
            }
            1 => {
                let Some(e) = zero(*p) else { return false };
                n.text = b[*p..e].to_vec();
                *p = e + 1;
            }
            2 | 3 => match le(4) {
                Some(v) => n.num = v,
                None => return false,
            },
            7 | 10 => match le(8) {
                Some(v) => n.num = v,
                None => return false,
            },
            _ => return false,
        }
        map.kids.push(n);
    }
    depth == 0 // only the outermost map may end with the file
}

fn write_map(map: &Node, out: &mut Vec<u8>) {
    for n in &map.kids {
        out.push(n.kind);
        out.extend(&n.key);
        out.push(0);
        match n.kind {
            0 => write_map(n, out),
            1 => {
                out.extend(&n.text);
                out.push(0);
            }
            2 | 3 => out.extend(&(n.num as u32).to_le_bytes()),
            _ => out.extend(&n.num.to_le_bytes()),
        }
    }
    out.push(8);
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.display())
}

/// The id Steam gives a non-Steam shortcut (its art is named after it).
pub fn shortcut_appid(exe: &Path, name: &str) -> u32 {
    crc32(format!("{}{name}", quoted(exe)).as_bytes()) | 0x8000_0000
}

/// The shortcut is in this account's list: same name or same program.
pub fn has_shortcut(s: &Steam, name: &str, exe: &Path) -> bool {
    let Ok(bytes) = fs::read(s.config.join("shortcuts.vdf")) else { return false };
    let mut root = Node::default();
    if !parse_map(&bytes, &mut 0, &mut root, 0) {
        return false;
    }
    root.find("shortcuts").is_some_and(|list| list.kids.iter().any(|n| ours(n, name, exe)))
}

fn ours(n: &Node, name: &str, exe: &Path) -> bool {
    let same = |a: Option<&[u8]>, b: &str| a.is_some_and(|a| String::from_utf8_lossy(a).to_lowercase() == b.to_lowercase());
    n.kind == 0 && (same(n.get_text("AppName"), name) || same(n.get_text("Exe"), &quoted(exe)))
}

/// Adds the shortcut, or updates the one already there, and saves its art.
/// The list as it was stays beside it as shortcuts.vdf.bak.
pub fn add(s: &Steam, sc: &Shortcut) -> Result<u32, Error> {
    let vdf = s.config.join("shortcuts.vdf");
    let mut root = Node::default();
    if let Some(bytes) = fs::read(&vdf).ok().filter(|b| !b.is_empty()) {
        if !parse_map(&bytes, &mut 0, &mut root, 0) {
            return Err(Error::Unreadable);
        }
        let _ = fs::write(s.config.join("shortcuts.vdf.bak"), &bytes);
    }
    if root.find("shortcuts").is_none() {
        root.kids.insert(0, Node { kind: 0, key: b"shortcuts".to_vec(), ..Default::default() });
    }
    let list = root.find("shortcuts").unwrap();
    let at = match list.kids.iter().position(|n| ours(n, &sc.name, &sc.exe)) {
        Some(at) => at,
        None => {
            let mut n = Node { kind: 0, key: list.kids.len().to_string().into_bytes(), ..Default::default() };
            n.set_text("ShortcutPath", "");
            n.set_int("IsHidden", 0);
            n.set_int("AllowDesktopConfig", 1);
            n.set_int("AllowOverlay", 1);
            n.set_int("OpenVR", 0);
            n.set_int("Devkit", 0);
            n.set_text("DevkitGameID", "");
            n.set_int("DevkitOverrideAppID", 0);
            n.set_int("LastPlayTime", 0);
            n.set_text("FlatpakAppID", "");
            n.kids.push(Node { kind: 0, key: b"tags".to_vec(), ..Default::default() });
            list.kids.push(n);
            list.kids.len() - 1
        }
    };
    let appid = shortcut_appid(&sc.exe, &sc.name);
    let grid = s.config.join("grid");
    let _ = fs::create_dir_all(&grid);
    let mut icon = None;
    for (kind, pic) in ART_KINDS.iter().zip(&sc.art) {
        let Some((bytes, png)) = pic else { continue };
        let base = grid.join(format!("{appid}{}", kind.suffix()));
        let _ = fs::remove_file(base.with_extension("png"));
        let _ = fs::remove_file(base.with_extension("jpg"));
        let file = base.with_extension(if *png { "png" } else { "jpg" });
        crate::files::write_file(&file, bytes).map_err(|_| Error::WriteArt)?;
        if *kind == ArtKind::Icon {
            icon = Some(file);
        }
    }
    let e = &mut list.kids[at];
    e.set_int("appid", appid);
    e.set_text("AppName", &sc.name);
    e.set_text("Exe", &quoted(&sc.exe));
    e.set_text("StartDir", &quoted(&sc.start_dir));
    e.set_text("icon", &icon.unwrap_or_else(|| sc.exe.clone()).display().to_string());
    e.set_text("LaunchOptions", &sc.launch_options);
    let mut out = Vec::new();
    write_map(&root, &mut out);
    crate::files::write_file(&vdf, &out).map_err(|_| Error::WriteList)?;
    Ok(appid)
}

// ---- SteamGridDB -----------------------------------------------------------------------

fn sgdb_get(agent_name: &str, key: &str, path: &str) -> Result<Value, Error> {
    let url = format!("{SGDB}{path}");
    let agent = update::agent(&url, agent_name, false).map_err(Error::Net)?;
    let (status, bytes) = update::body(agent.get(&url).header("Authorization", format!("Bearer {key}")).call(), 8 << 20).map_err(Error::Net)?;
    if status == 401 || status == 403 {
        return Err(Error::BadKey);
    }
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| if status >= 400 { Error::Net(Net::Status(status)) } else { Error::Answer })?;
    if json["success"].as_bool() != Some(true) {
        return Err(if status >= 400 { Error::Net(Net::Status(status)) } else { Error::Answer });
    }
    Ok(json)
}

fn url_part(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The game's art on SteamGridDB, looked up by `search` (the original game's
/// name: SteamGridDB knows it by that one).
pub fn sgdb_fetch(agent_name: &str, key: &str, search: &str) -> Result<Art, Error> {
    let found = sgdb_get(agent_name, key, &format!("/search/autocomplete/{}", url_part(search)))?;
    let games = found["data"].as_array().cloned().unwrap_or_default();
    let game = games
        .iter()
        .find(|g| g["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(search)))
        .or(games.first())
        .ok_or_else(|| Error::NoGame(search.to_owned()))?;
    let id = game["id"].as_u64().unwrap_or(0);
    let filter = "&types=static&nsfw=false&humor=false&epilepsy=false";
    let paths = [
        format!("/grids/game/{id}?dimensions=600x900&mimes=image/png,image/jpeg{filter}"),
        format!("/grids/game/{id}?dimensions=920x430,460x215&mimes=image/png,image/jpeg{filter}"),
        format!("/heroes/game/{id}?mimes=image/png,image/jpeg{filter}"),
        format!("/logos/game/{id}?mimes=image/png{filter}"),
        format!("/icons/game/{id}?mimes=image/png{filter}"),
    ];
    let mut art = Art { game: game["name"].as_str().unwrap_or(search).to_owned(), ..Default::default() };
    for (k, path) in paths.iter().enumerate() {
        let list = match sgdb_get(agent_name, key, path) {
            Ok(l) => l,
            // the first answer says whether the key works at all
            Err(e) if k == 0 => return Err(e),
            Err(_) => continue,
        };
        for d in list["data"].as_array().into_iter().flatten().take(24) {
            let url = d["url"].as_str().unwrap_or_default();
            if url.starts_with("https://") {
                art.lists[k].push(Image {
                    url: url.to_owned(),
                    thumb: d["thumb"].as_str().filter(|t| t.starts_with("https://")).unwrap_or(url).to_owned(),
                    png: d["mime"].as_str() != Some("image/jpeg"),
                });
            }
        }
    }
    Ok(art)
}

/// A picture's bytes from the web (https only).
pub fn download(agent_name: &str, url: &str) -> Option<Vec<u8>> {
    let agent = update::agent(url, agent_name, true).ok()?;
    update::body(agent.get(url).call(), 32 << 20).ok().map(|(_, b)| b).filter(|b| !b.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psx-launcher-steam-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_last_account_and_its_folder() {
        let root = temp("find");
        fs::create_dir_all(root.join("config")).unwrap();
        let a = ID64_BASE + 1000;
        let b = ID64_BASE + 2000;
        fs::write(
            root.join("config\\loginusers.vdf"),
            format!("\"users\"\n{{\n\t\"{a}\"\n\t{{\n\t\t\"AccountName\"\t\"old\"\n\t\t\"Timestamp\"\t\"5\"\n\t}}\n\t\"{b}\"\n\t{{\n\t\t\"AccountName\"\t\"me\"\n\t\t\"PersonaName\"\t\"Me Here\"\n\t\t\"MostRecent\"\t\"1\"\n\t\t\"Timestamp\"\t\"3\"\n\t}}\n}}\n"),
        )
        .unwrap();
        assert_eq!(find(Some(&root)).unwrap_err(), Error::NotInstalled);
        fs::create_dir_all(root.join("userdata\\2000\\config")).unwrap();
        let s = find(Some(&root)).unwrap();
        assert_eq!((s.config, s.account.as_str()), (root.join("userdata\\2000\\config"), "Me Here"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_shortcut_goes_in_once_and_the_rest_of_the_list_stays() {
        let root = temp("add");
        let config = root.join("userdata\\7\\config");
        fs::create_dir_all(&config).unwrap();
        // someone else's shortcut, and a key Steam keeps after the list
        let mut other = Node { kind: 0, key: b"0".to_vec(), ..Default::default() };
        other.set_text("AppName", "Other");
        other.set_int("appid", 42);
        let list = Node { kind: 0, key: b"shortcuts".to_vec(), kids: vec![other], ..Default::default() };
        let extra = Node { kind: 1, key: b"x".to_vec(), text: b"y".to_vec(), ..Default::default() };
        let mut before = Vec::new();
        write_map(&Node { kids: vec![list, extra], ..Default::default() }, &mut before);
        fs::write(config.join("shortcuts.vdf"), &before).unwrap();
        let s = Steam { root: root.clone(), config: config.clone(), account: String::new() };
        let sc = Shortcut {
            name: "Game".into(),
            exe: PathBuf::from("C:\\G\\Game Launcher.exe"),
            start_dir: PathBuf::from("C:\\G"),
            launch_options: "--play".into(),
            art: [None, None, None, None, Some((vec![1, 2, 3], true))],
        };
        assert!(!has_shortcut(&s, "Game", &sc.exe));
        let id = add(&s, &sc).unwrap();
        assert_eq!(id, shortcut_appid(&sc.exe, "Game"));
        assert!(id & 0x8000_0000 != 0);
        add(&s, &sc).unwrap(); // again: updated, not doubled
        assert!(has_shortcut(&s, "game", Path::new("C:\\elsewhere.exe")));
        let mut root_node = Node::default();
        assert!(parse_map(&fs::read(config.join("shortcuts.vdf")).unwrap(), &mut 0, &mut root_node, 0));
        let list = root_node.find("shortcuts").unwrap();
        assert_eq!(list.kids.len(), 2);
        assert_eq!(list.kids[1].get_text("LaunchOptions"), Some(&b"--play"[..]));
        assert_eq!(list.kids[1].get_text("Exe"), Some(&b"\"C:\\G\\Game Launcher.exe\""[..]));
        assert!(root_node.find("x").is_some());
        assert_eq!(fs::read(config.join(format!("grid\\{id}_icon.png"))).unwrap(), [1, 2, 3]);
        assert!(fs::read(config.join("shortcuts.vdf.bak")).unwrap().len() > before.len(), "the .bak is the list before the second add");
        // a broken list is left alone
        fs::write(config.join("shortcuts.vdf"), b"\x00shortcuts\x00\x01").unwrap();
        assert_eq!(add(&s, &sc).unwrap_err(), Error::Unreadable);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn crc_matches_the_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
