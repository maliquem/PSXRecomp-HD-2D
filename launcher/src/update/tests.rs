use super::*;
use crate::game::UpdateSection;
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer as _;
use std::io::{BufRead as _, BufReader, Cursor};
use std::net::TcpListener;

fn game() -> GameConfig {
    let mut g = crate::game::config();
    g.game.name = "Wyrmbreath IV".into();
    g.game.registry_key = "Wyrmbreath".into();
    g.update = Some(UpdateSection { repo: "x/y".into(), key: String::new() });
    g
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("psx-launcher-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn put(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn get_text(dir: &Path, rel: &str) -> Option<String> {
    fs::read_to_string(dir.join(rel)).ok()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn versions() {
    assert!(newer("1.1.0", "1.0.0") && newer("v1.0.1", "1.0.0") && newer("1.10.0", "1.9.0"));
    assert!(newer("1.0.1-hotfix", "1.0.0"));
    assert!(!newer("1.0.0", "1.0.0") && !newer("1.1", "1.0.0") && !newer("x.2.0", "1.0.0") && !newer("1.1.0", ""));
    assert_eq!(short_version("v1.1.0"), "1.1");
    assert_eq!(short_version("1.1.2"), "1.1.2");
}

#[test]
fn only_https_but_for_this_machine() {
    assert_eq!(allowed("https://api.github.com/x"), Ok(true));
    assert_eq!(allowed("http://127.0.0.1:8000/latest"), Ok(false));
    assert_eq!(allowed("http://localhost/latest"), Ok(false));
    assert_eq!(allowed("http://127.0.0.1.example.com/"), Err(Net::OnlyHttps));
    assert_eq!(allowed("http://127.0.0.1@example.com/"), Err(Net::OnlyHttps));
    assert_eq!(allowed("http://example.com/"), Err(Net::OnlyHttps));
    assert_eq!(allowed("ftp://x/"), Err(Net::OnlyHttps));
    assert_eq!(allowed("latest"), Err(Net::BadAddress));
}

/// A throwaway key, signed by .NET the way tools/update-key.ps1 signs.
#[test]
fn a_signature_from_the_release_script_is_taken() {
    let key = unhex("B18B63E741F521AF79CCDD70EDAF912D28DAA8886F97147BFCFA52DA07674FF5C1452123E47EE7DF7C56DA39EB690B5F7F04DE412DDECB19A763AEC700E6615F");
    let sig = unhex("DB2A18B74139DAD6C622B73B63104E7E71C7B0A70190FCFF4BA13808F4E4DA0AE1E52EA47ABA1F1D69AF53715ECE9EAD95457C5A76264A23E98E2D2E372F5A58");
    let hash = "e6a39ba1c067edf949f7e2906b801d919d1f36f4fd52987d149303e5f11a8607";
    assert!(signed(&key, "Wyrmbreath IV", "1.1.0", hash, &sig));
    assert!(!signed(&key, "Wyrmbreath IV", "1.2.0", hash, &sig));
    assert!(!signed(&key, "Savage Arms 2", "1.1.0", hash, &sig));
    assert!(!signed(&key, "Wyrmbreath IV", "1.1.0", &hash.replace('6', "7"), &sig));
    assert!(!signed(&[], "Wyrmbreath IV", "1.1.0", hash, &sig));
    assert!(!signed(&key, "Wyrmbreath IV", "1.1.0", hash, &sig[..63]));
}

#[test]
fn release_answers() {
    let g = game();
    let body = |tag: &str, assets: &str| format!(r#"{{"tag_name":"{tag}","body":"notes","assets":[{assets}]}}"#);
    let zip = r#"{"name":"Wyrmbreath-1.1.0-windows-x64.zip","browser_download_url":"https://h/z","size":7}"#;
    let sig = r#"{"name":"Wyrmbreath-1.1.0-windows-x64.zip.sig","browser_download_url":"https://h/s","size":64}"#;
    let check = |b: String| release(&g, "1.0.0", b.as_bytes());
    let Ok(Check::Available(r)) = check(body("v1.1.0", &format!("{zip},{sig}"))) else { panic!() };
    assert_eq!((r.version.as_str(), r.notes.as_str(), r.zip_url.as_str(), r.sig_url.as_str(), r.size), ("1.1.0", "notes", "https://h/z", "https://h/s", 7));
    assert_eq!(check(body("v1.0.0", "")), Ok(Check::Latest));
    assert_eq!(check(body("v1.1.0", zip)), Err(Error::NoPackage("1.1.0".into())));
    assert_eq!(check(body("nightly", "")), Err(Error::NoVersion));
    assert_eq!(check(body(r"1.1.0\\..\\..", "")), Err(Error::NoVersion));
    assert_eq!(check("<html>".into()), Err(Error::Unreachable(Net::NoAnswer)));
}

/// An installed 1.0 and an unpacked 1.1: one file changed, one added, one
/// gone, one renamed in case only, the player's own file beside them.
fn installed(name: &str) -> (PathBuf, PathBuf) {
    let g = game();
    let dir = temp(name);
    put(&dir, LIST, "a.txt\r\ngone.txt\r\nSame.txt\r\nkit/bin/psxrecomp-game.exe\r\n");
    for (f, text) in [("a.txt", "old a"), ("gone.txt", "gone"), ("Same.txt", "same"), (GENERATOR, "gen 1"), ("mine.sav", "mine")] {
        put(&dir, f, text);
    }
    let new = unpacked(&g, &dir);
    put(&new, LIST, "package_files.txt\na.txt\nsame.txt\nsub/new.txt\nkit/bin/psxrecomp-game.exe\n");
    for (f, text) in [("a.txt", "new a"), ("same.txt", "same"), ("sub\\new.txt", "new"), (GENERATOR, "gen 1")] {
        put(&new, f, text);
    }
    put(&dir, "update\\x.zip", "zip");
    (dir, new)
}

#[test]
fn apply_puts_the_new_package_over_the_folder() {
    let g = game();
    let (dir, new) = installed("apply");
    assert_eq!(apply(&g, &dir), Ok(()));
    assert_eq!(get_text(&dir, "a.txt").as_deref(), Some("new a"));
    assert_eq!(get_text(&dir, "sub\\new.txt").as_deref(), Some("new"));
    assert_eq!(get_text(&dir, "same.txt").as_deref(), Some("same"));
    assert_eq!(get_text(&dir, "gone.txt"), None);
    assert_eq!(get_text(&dir, "mine.sav").as_deref(), Some("mine"));
    assert_eq!(get_text(&dir, "update\\previous\\a.txt").as_deref(), Some("old a"));
    assert_eq!(get_text(&dir, "update\\rebuild.txt").as_deref(), Some("link\n"));
    assert!(get_text(&dir, LIST).unwrap().contains("sub/new.txt"));
    assert!(!new.exists() && !dir.join("update\\x.zip").exists());

    let (dir, new) = installed("apply-generator");
    put(&new, GENERATOR, "gen 2");
    assert_eq!(apply(&g, &dir), Ok(()));
    assert_eq!(get_text(&dir, "update\\rebuild.txt").as_deref(), Some("build\n"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_apply_puts_every_file_back() {
    let g = game();
    let (dir, _) = installed("undo");
    put(&dir, "sub", "a file where the new package has a folder");
    assert_eq!(apply(&g, &dir), Err(Error::Write("sub\\new.txt".into())));
    assert_eq!(get_text(&dir, "a.txt").as_deref(), Some("old a"));
    assert_eq!(get_text(&dir, "gone.txt").as_deref(), Some("gone"));
    assert!(get_text(&dir, LIST).unwrap().contains("gone.txt"));
    assert_eq!(get_text(&dir, "update\\rebuild.txt"), None);

    // a file held open by another program cannot be moved aside
    let (dir, _) = installed("locked");
    use std::os::windows::fs::OpenOptionsExt as _;
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(dir.join("a.txt")).unwrap();
    assert_eq!(apply(&g, &dir), Err(Error::Replace("a.txt".into())));
    drop(held);
    assert_eq!(get_text(&dir, "a.txt").as_deref(), Some("old a"));
    assert!(get_text(&dir, LIST).unwrap().contains("gone.txt"));
    let _ = fs::remove_dir_all(&dir);
}

/// The launcher's own exe is among the files replaced while it runs.
#[test]
fn a_running_exe_is_replaced() {
    let g = game();
    let dir = temp("running");
    fs::copy(r"C:\Windows\System32\PING.EXE", dir.join("launcher.exe")).unwrap();
    put(&unpacked(&g, &dir), LIST, "launcher.exe\n");
    put(&unpacked(&g, &dir), "launcher.exe", "new");
    let mut running = std::process::Command::new(dir.join("launcher.exe"))
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let result = apply(&g, &dir);
    let still = running.try_wait().unwrap().is_none();
    let _ = running.kill();
    let _ = running.wait();
    assert!(still, "the exe had ended: nothing was tested");
    assert_eq!(result, Ok(()));
    assert_eq!(get_text(&dir, "launcher.exe").as_deref(), Some("new"));
    assert!(dir.join("update\\previous\\launcher.exe").is_file());
    let _ = fs::remove_dir_all(&dir);
}

/// A server that does not speak TLS: the failure has its own sentence.
#[test]
fn a_failed_secure_connection_is_named() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://127.0.0.1:{}/", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else { return };
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
    });
    assert_eq!(read(&url, "test", 64), Err(Net::Secure));
}

/// A local server for `answers` (path, body), as --update-api's.
fn serve(listener: TcpListener, answers: Vec<(&'static str, Vec<u8>)>) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let first = lines.next().unwrap_or_default();
            lines.take_while(|l| !l.is_empty()).for_each(drop);
            let path = first.split(' ').nth(1).unwrap_or_default();
            let (status, body) = answers.iter().find(|a| a.0 == path).map_or(("404 Not Found", &[][..]), |a| ("200 OK", &a.1[..]));
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
        }
    });
}

#[test]
fn check_and_fetch_from_a_local_server() {
    let g = game();
    let signing = SigningKey::from_slice(&[7; 32]).unwrap();
    let key = signing.verifying_key().to_encoded_point(false).as_bytes()[1..].to_vec();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in [("Wyrmbreath/package_files.txt", "a.txt\n"), ("Wyrmbreath/a.txt", "new a")] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let zip = zip.finish().unwrap().into_inner();
    let hash = format!("{:x}", Sha256::digest(&zip));
    let sig: Signature = signing.sign(format!("Wyrmbreath IV 1.1.0\n{hash}").as_bytes());

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let name = zip_name(&g, "1.1.0");
    let latest = format!(
        r#"{{"tag_name":"v1.1.0","assets":[{{"name":"{name}","browser_download_url":"{base}/zip","size":{}}},{{"name":"{name}.sig","browser_download_url":"{base}/sig"}}]}}"#,
        zip.len()
    );
    serve(listener, vec![("/latest", latest.into_bytes()), ("/zip", zip.clone()), ("/sig", sig.to_bytes().to_vec())]);

    assert_eq!(check(&g, "1.0.0", Some(&format!("{base}/none"))), Err(Error::NoRelease));
    let Ok(Check::Available(r)) = check(&g, "1.0.0", Some(&format!("{base}/latest"))) else { panic!() };
    let dir = temp("fetch");
    let progress = Progress::default();
    // another key: refused, and the zip does not stay
    let other = SigningKey::from_slice(&[9; 32]).unwrap().verifying_key().to_encoded_point(false).as_bytes()[1..].to_vec();
    assert_eq!(fetch(&g, &other, "1.0.0", &dir, &r, &progress), Err(Error::BadSignature));
    assert!(!dir.join("update").join(&name).exists() && !dir.join("update\\new").exists());
    progress.cancel.store(true, Ordering::Relaxed);
    assert_eq!(fetch(&g, &key, "1.0.0", &dir, &r, &progress), Err(Error::Cancelled));
    assert!(!dir.join("update").join(&name).exists());
    progress.cancel.store(false, Ordering::Relaxed);
    assert_eq!(fetch(&g, &key, "1.0.0", &dir, &r, &progress), Ok(()));
    assert_eq!(progress.permille.load(Ordering::Relaxed), 1000);
    assert_eq!(get_text(&unpacked(&g, &dir), "a.txt").as_deref(), Some("new a"));
    let missing = Release { sig_url: format!("{base}/none"), ..r };
    assert_eq!(fetch(&g, &key, "1.0.0", &dir, &missing, &progress), Err(Error::Signature(Net::Status(404))));
    let _ = fs::remove_dir_all(&dir);
}
