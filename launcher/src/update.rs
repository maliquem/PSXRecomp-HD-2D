//! Update: the newest release on GitHub, its signed zip, and putting it over
//! the game folder through <game>\update. The release names, the signed text
//! and the key are the old launchers'. The player's saves are never touched
//! here (states.rs does the save states).

use crate::game::GameConfig;
use crate::{files, kit, userdata};
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha256};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

const LIST: &str = "package_files.txt";
/// Equal in both packages: the update only links again.
const GENERATOR: &str = "kit\\bin\\psxrecomp-game.exe";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    /// "1.1.0": the tag without its v
    pub version: String,
    pub notes: String,
    pub zip_url: String,
    pub sig_url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    Latest,
    Available(Release),
}

/// Why a transfer failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Net {
    NoAnswer,
    NoInternet,
    Status(u16),
    Stopped,
    OnlyHttps,
    BadAddress,
    Secure,
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    NoRelease,
    Unreachable(Net),
    NoVersion,
    NoPackage(String),
    Signature(Net),
    Download(Net),
    Cancelled,
    BadSignature,
    Unpack,
    NoFileList,
    Replace(String),
    Write(String),
}

/// What the download tells the window, and the window's Cancel.
#[derive(Default)]
pub struct Progress {
    pub permille: AtomicUsize,
    pub cancel: AtomicBool,
}

// ---- versions -------------------------------------------------------------------

/// "1.2.3" or "v1.2.3" (a suffix after the third number is allowed).
fn parse_version(v: &str) -> Option<[u32; 3]> {
    let v = v.strip_prefix(['v', 'V']).unwrap_or(v);
    let mut out = [0; 3];
    let mut parts = v.splitn(3, '.');
    for (i, o) in out.iter_mut().enumerate() {
        let part = parts.next()?;
        let digits = part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len());
        if i < 2 && digits != part.len() {
            return None;
        }
        *o = part[..digits].parse().ok()?;
    }
    Some(out)
}

/// a > b; false when either is no version.
pub fn newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(x), Some(y)) if x > y)
}

/// "v1.1.0" -> "1.1".
pub fn short_version(v: &str) -> &str {
    let v = v.strip_prefix(['v', 'V']).unwrap_or(v);
    match v.strip_suffix(".0") {
        Some(s) if s.contains('.') => s,
        _ => v,
    }
}

// ---- network --------------------------------------------------------------------

/// https only; plain http for this machine alone (--update-api's test server).
/// Ok(true): https.
fn allowed(url: &str) -> Result<bool, Net> {
    if url.starts_with("https://") {
        return Ok(true);
    }
    let rest = url.strip_prefix("http://").ok_or(if url.contains("://") { Net::OnlyHttps } else { Net::BadAddress })?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.split(':').next().unwrap_or_default();
    if !authority.contains('@') && (host == "127.0.0.1" || host == "localhost") { Ok(false) } else { Err(Net::OnlyHttps) }
}

fn net(e: ureq::Error) -> Net {
    use std::io::ErrorKind;
    use ureq::Error as E;
    match e {
        E::StatusCode(code) => Net::Status(code),
        E::Timeout(_) => Net::NoAnswer,
        E::HostNotFound | E::ConnectionFailed | E::ConnectProxyFailed(_) => Net::NoInternet,
        E::BadUri(_) => Net::BadAddress,
        E::Tls(_) | E::Rustls(_) => Net::Secure,
        // a failed handshake comes out of the socket
        E::Io(e) if e.kind() == ErrorKind::InvalidData => Net::Secure,
        E::Io(e) if e.kind() == ErrorKind::ConnectionRefused => Net::NoInternet,
        E::Io(e) if e.kind() == ErrorKind::TimedOut => Net::NoAnswer,
        e => Net::Other(e.to_string()),
    }
}

/// Windows' certificates and proxy, as the old launchers' WinHTTP had.
/// `status_errors` false: a 4xx or 5xx answer comes back with its body (the
/// RetroAchievements and SteamGridDB errors are in it).
pub(crate) fn agent(url: &str, agent_name: &str, status_errors: bool) -> Result<ureq::Agent, Net> {
    let https = allowed(url)?;
    let secs = |s| Some(Duration::from_secs(s));
    let mut config = ureq::Agent::config_builder()
        .https_only(https) // a redirect never leaves https
        .user_agent(agent_name)
        .http_status_as_error(status_errors)
        .timeout_resolve(secs(10))
        .timeout_connect(secs(10))
        .timeout_recv_response(secs(30))
        .timeout_per_read(secs(30)) // a stalled download, however big it is
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build());
    if !https {
        // this machine's test server is never behind the proxy
        config = config.proxy(None);
    }
    Ok(config.build().into())
}

fn get(url: &str, agent_name: &str) -> Result<ureq::http::Response<ureq::Body>, Net> {
    agent(url, agent_name, true)?.get(url).header("Accept", "application/vnd.github+json, */*").call().map_err(net)
}

/// A body of at most `limit` bytes, whatever the status.
pub(crate) fn body(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>, limit: u64) -> Result<(u16, Vec<u8>), Net> {
    let r = r.map_err(net)?;
    let status = r.status().as_u16();
    Ok((status, r.into_body().into_with_config().limit(limit).read_to_vec().map_err(net)?))
}

fn read(url: &str, agent_name: &str, limit: u64) -> Result<Vec<u8>, Net> {
    get(url, agent_name)?.into_body().into_with_config().limit(limit).read_to_vec().map_err(net)
}

pub fn agent_name(game: &GameConfig, version: &str) -> String {
    format!("{}-Launcher/{version} (Windows)", game.game.registry_key)
}

// ---- check ----------------------------------------------------------------------

pub fn zip_name(game: &GameConfig, version: &str) -> String {
    format!("{}-{version}-windows-x64.zip", game.game.registry_key)
}

/// `api`: --update-api, in place of the repository's newest release on GitHub.
pub fn check(game: &GameConfig, current: &str, api: Option<&str>) -> Result<Check, Error> {
    let repo = &game.update.as_ref().ok_or(Error::NoRelease)?.repo;
    let url = api.map_or_else(|| format!("https://api.github.com/repos/{repo}/releases/latest"), str::to_owned);
    match read(&url, &agent_name(game, current), 8 << 20) {
        Err(Net::Status(404)) => Err(Error::NoRelease),
        Err(n) => Err(Error::Unreachable(n)),
        Ok(body) => release(game, current, &body),
    }
}

fn release(game: &GameConfig, current: &str, body: &[u8]) -> Result<Check, Error> {
    let j: serde_json::Value = serde_json::from_slice(body).map_err(|_| Error::Unreachable(Net::NoAnswer))?;
    let tag = j["tag_name"].as_str().unwrap_or_default();
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    // the version becomes part of a file name: nothing that leaves the folder
    if parse_version(version).is_none() || !version.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c)) {
        return Err(Error::NoVersion);
    }
    if !newer(version, current) {
        return Ok(Check::Latest);
    }
    let zip = zip_name(game, version);
    let mut r = Release { version: version.to_owned(), notes: j["body"].as_str().unwrap_or_default().to_owned(), ..Default::default() };
    for a in j["assets"].as_array().into_iter().flatten() {
        let name = a["name"].as_str().unwrap_or_default();
        let url = a["browser_download_url"].as_str().unwrap_or_default();
        if name == zip {
            r.zip_url = url.to_owned();
            r.size = a["size"].as_u64().unwrap_or(0);
        } else if name.strip_suffix(".sig") == Some(zip.as_str()) {
            r.sig_url = url.to_owned();
        }
    }
    if r.zip_url.is_empty() || r.sig_url.is_empty() {
        return Err(Error::NoPackage(version.to_owned()));
    }
    Ok(Check::Available(r))
}

// ---- download -------------------------------------------------------------------

pub fn sha256_file(path: &Path) -> Option<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path).ok()?, &mut hash).ok()?;
    Some(format!("{:x}", hash.finalize()))
}

/// The text the release is signed over (tools/update-key.ps1): this version and
/// this file. `key`: the 64 bytes X||Y; `sig`: the 64 bytes r||s.
pub fn signed(key: &[u8], name: &str, version: &str, sha256_hex: &str, sig: &[u8]) -> bool {
    let point: Vec<u8> = std::iter::once(4).chain(key.iter().copied()).collect(); // uncompressed
    let (Ok(key), Ok(sig)) = (VerifyingKey::from_sec1_bytes(&point), Signature::from_slice(sig)) else { return false };
    key.verify(format!("{name} {version}\n{sha256_hex}").as_bytes(), &sig).is_ok()
}

fn download(url: &str, agent_name: &str, to: &Path, size: u64, p: &Progress) -> Result<(), Error> {
    let response = get(url, agent_name).map_err(Error::Download)?;
    let total = response.body().content_length().filter(|&n| n > 0).unwrap_or(size);
    let mut body = response.into_body().into_reader();
    let disk = |e: std::io::Error| Error::Download(Net::Other(e.to_string()));
    let mut copy = || -> Result<(), Error> {
        let mut file = fs::File::create(to).map_err(disk)?;
        let mut buf = vec![0; 64 * 1024];
        let mut done = 0u64;
        loop {
            if p.cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let n = body.read(&mut buf).map_err(|_| Error::Download(Net::Stopped))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(disk)?;
            done += n as u64;
            if total > 0 {
                p.permille.store((done.saturating_mul(1000) / total).min(1000) as usize, Ordering::Relaxed);
            }
        }
        if total > 0 && done != total {
            return Err(Error::Download(Net::Stopped));
        }
        file.sync_all().map_err(disk)
    };
    copy().inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// The package unpacked by `fetch`: <game>\update\new\<registry_key>.
pub fn unpacked(game: &GameConfig, game_dir: &Path) -> PathBuf {
    game_dir.join("update").join("new").join(&game.game.registry_key)
}

/// Downloads the release, checks its signature and unpacks it. Nothing outside
/// <game>\update changes.
pub fn fetch(game: &GameConfig, key: &[u8], current: &str, game_dir: &Path, r: &Release, p: &Progress) -> Result<(), Error> {
    let dir = game_dir.join("update");
    let zip = dir.join(zip_name(game, &r.version));
    let ua = agent_name(game, current);
    fs::create_dir_all(&dir).map_err(|e| Error::Download(Net::Other(e.to_string())))?;
    p.permille.store(0, Ordering::Relaxed);
    let sig = read(&r.sig_url, &ua, 4096).map_err(Error::Signature)?;
    if !fs::metadata(&zip).is_ok_and(|m| m.len() == r.size) {
        download(&r.zip_url, &ua, &zip, r.size, p)?;
    }
    p.permille.store(1000, Ordering::Relaxed);
    if !sha256_file(&zip).is_some_and(|hash| signed(key, &game.game.name, &r.version, &hash, &sig)) {
        let _ = fs::remove_file(&zip);
        return Err(Error::BadSignature);
    }
    if p.cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let new = dir.join("new");
    userdata::remove_folder(&new);
    let unzip = || -> Option<()> {
        fs::create_dir_all(&new).ok()?;
        zip::ZipArchive::new(fs::File::open(&zip).ok()?).ok()?.extract(&new).ok()
    };
    unzip().ok_or(Error::Unpack)?;
    if !unpacked(game, game_dir).join(LIST).is_file() {
        return Err(Error::NoFileList);
    }
    Ok(())
}

// ---- apply ----------------------------------------------------------------------

fn same_file(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
    size(a).is_some() && size(a) == size(b) && sha256_file(a).is_some_and(|h| Some(h) == sha256_file(b))
}

/// The files replaced, removed and added so far, to undo them.
struct Swap<'a> {
    game_dir: &'a Path,
    previous: PathBuf,
    moved: Vec<String>,
    added: Vec<String>,
}

impl Swap<'_> {
    /// Moves the file to update\previous: the running launcher can be renamed,
    /// not overwritten.
    fn set_aside(&mut self, rel: &str) -> bool {
        let from = self.game_dir.join(rel);
        if !from.is_file() {
            return true;
        }
        let to = self.previous.join(rel);
        let ok = to.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && fs::rename(&from, &to).is_ok();
        if ok {
            self.moved.push(rel.to_owned());
        }
        ok
    }

    fn put(&mut self, rel: &str, src: &Path) -> Result<(), Error> {
        let dst = self.game_dir.join(rel);
        let there = dst.is_file();
        if there && !self.set_aside(rel) {
            return Err(Error::Replace(rel.to_owned()));
        }
        if !there && !dst.exists() {
            self.added.push(rel.to_owned());
        }
        let ok = dst.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && fs::copy(src, &dst).is_ok();
        if ok { Ok(()) } else { Err(Error::Write(rel.to_owned())) }
    }

    fn undo(&self) {
        for rel in &self.added {
            let _ = fs::remove_file(self.game_dir.join(rel));
        }
        for rel in &self.moved {
            let dst = self.game_dir.join(rel);
            let _ = fs::remove_file(&dst);
            let _ = fs::rename(self.previous.join(rel), &dst);
        }
    }
}

/// Puts the unpacked package over the game folder and asks for the build again
/// (update\rebuild.txt). A failure puts every file back.
pub fn apply(game: &GameConfig, game_dir: &Path) -> Result<(), Error> {
    let upd = game_dir.join("update");
    let root = unpacked(game, game_dir);
    let now = userdata::package_list(&root.join(LIST));
    if now.is_empty() {
        return Err(Error::NoFileList);
    }
    let before = userdata::package_list(&game_dir.join(LIST));
    let mut swap = Swap { game_dir, previous: upd.join("previous"), moved: Vec::new(), added: Vec::new() };
    userdata::remove_folder(&swap.previous);
    let rebuild = if same_file(&game_dir.join(GENERATOR), &root.join(GENERATOR)) { "link\n" } else { "build\n" };
    let result = (|| {
        for rel in &now {
            let src = root.join(rel);
            if src.is_file() && !same_file(&src, &game_dir.join(rel)) {
                swap.put(rel, &src)?;
            }
        }
        files::write_file(&kit::rebuild_file(game_dir), rebuild.as_bytes()).map_err(|_| Error::Write("update\\rebuild.txt".into()))
    })();
    if let Err(e) = result {
        swap.undo();
        return Err(e);
    }
    // gone from the new package (Windows names: the case does not matter)
    let keep: std::collections::HashSet<String> = now.iter().map(|r| r.to_lowercase()).collect();
    for rel in before.iter().filter(|r| !keep.contains(&r.to_lowercase())) {
        swap.set_aside(rel);
    }
    userdata::remove_folder(&upd.join("new"));
    for entry in fs::read_dir(&upd).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
