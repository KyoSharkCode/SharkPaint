//! Updates against a small local server that answers like GitHub: no internet needed.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sharkpaint::net::{self, Http};
use sharkpaint::update::{self, Server};

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;

const LATEST: &str = "/repos/KyoSharkCode/SharkPaint/releases/latest";

/// Serves the bodies in `routes` by path; anything else is a 404.
fn serve() -> (String, Routes) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let routes: Routes = Arc::default();
    let shared = routes.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&request);
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let body = shared.lock().unwrap().get(&path).cloned();
            let (status, body) = match body {
                Some(body) => ("200 OK", body),
                None => ("404 Not Found", b"no".to_vec()),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    (address, routes)
}

/// The JSON of a release with no files.
fn release(address: &str, tag: &str) -> Vec<u8> {
    format!(r#"{{"tag_name":"{tag}","html_url":"{address}/KyoSharkCode/SharkPaint/releases/tag/{tag}","assets":[]}}"#).into_bytes()
}

/// Publishes SharkPaint 99.0.0 with `installer`, for which GitHub gives `digest`
/// and which is said to be at `host`.
fn publish(address: &str, routes: &Routes, installer: &[u8], digest: Option<&str>, host: &str) {
    let name = "SharkPaint-99.0.0-Setup.exe";
    let digest = digest.map(|hash| format!(r#","digest":"sha256:{hash}""#)).unwrap_or_default();
    let json = format!(
        r#"{{"tag_name":"v99.0.0","html_url":"{address}/KyoSharkCode/SharkPaint/releases/tag/v99.0.0","assets":[{{"name":"{name}","size":{}{digest},"browser_download_url":"{host}/KyoSharkCode/SharkPaint/releases/download/v99.0.0/{name}"}}]}}"#,
        installer.len()
    );
    let mut routes = routes.lock().unwrap();
    routes.insert(LATEST.into(), json.into_bytes());
    routes.insert(format!("/KyoSharkCode/SharkPaint/releases/download/v99.0.0/{name}"), installer.to_vec());
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sharkpaint-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn tells_about_a_new_version() {
    let (address, routes) = serve();
    let server = Server::single(&address);
    let http = Http::new();
    routes.lock().unwrap().insert(LATEST.into(), release(&address, "v99.0.0"));
    let found = update::new_version(&http, &server).unwrap().expect("there is a new version");
    assert_eq!(found.version, "99.0.0");

    // The version in use, and an older one, are not news.
    let current = format!("v{}", env!("CARGO_PKG_VERSION"));
    routes.lock().unwrap().insert(LATEST.into(), release(&address, &current));
    assert_eq!(update::new_version(&http, &server).unwrap(), None);
    routes.lock().unwrap().insert(LATEST.into(), release(&address, "v0.0.1"));
    assert_eq!(update::new_version(&http, &server).unwrap(), None);

    // No release at all: GitHub answers 404.
    routes.lock().unwrap().clear();
    assert!(update::new_version(&http, &server).is_err());
}

#[test]
fn downloads_the_installer_and_checks_it() {
    let (address, routes) = serve();
    let server = Server::single(&address);
    let http = Http::new();
    let installer = vec![7u8; 300_000];
    publish(&address, &routes, &installer, Some(&net::sha256(&installer)), &address);
    let release = update::new_version(&http, &server).unwrap().unwrap();
    let folder = temp("instalador");
    let mut seen = Vec::new();
    let file = update::download_installer(&http, &server, &release, &folder, |received, total| seen.push((received, total))).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), installer);
    assert_eq!(seen.first(), Some(&(0, 300_000)));
    assert_eq!(seen.last(), Some(&(300_000, 300_000)));

    // Already downloaded and correct: it is not asked for again.
    routes.lock().unwrap().retain(|path, _| path.starts_with("/repos/"));
    assert_eq!(update::download_installer(&http, &server, &release, &folder, |_, _| {}).unwrap(), file);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_installer_that_cannot_be_checked_is_not_used() {
    let (address, routes) = serve();
    let server = Server::single(&address);
    let http = Http::new();
    let installer = b"instalador".to_vec();
    let folder = temp("instalador-malo");

    // Its fingerprint does not match.
    publish(&address, &routes, &installer, Some(&"0".repeat(64)), &address);
    let release = update::new_version(&http, &server).unwrap().unwrap();
    assert!(update::download_installer(&http, &server, &release, &folder, |_, _| {}).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "nothing is left behind");

    // GitHub gives no fingerprint.
    publish(&address, &routes, &installer, None, &address);
    let release = update::new_version(&http, &server).unwrap().unwrap();
    assert!(update::download_installer(&http, &server, &release, &folder, |_, _| {}).is_err());

    // It comes from somewhere else.
    publish(&address, &routes, &installer, Some(&net::sha256(&installer)), "http://127.0.0.1:9");
    let release = update::new_version(&http, &server).unwrap().unwrap();
    assert!(update::download_installer(&http, &server, &release, &folder, |_, _| {}).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_file_of_another_size_is_refused() {
    let (address, routes) = serve();
    let server = Server::single(&address);
    let http = Http::new();
    let installer = b"instalador".to_vec();
    let folder = temp("instalador-talla");
    publish(&address, &routes, &installer, Some(&net::sha256(&installer)), &address);
    let release = update::new_version(&http, &server).unwrap().unwrap();
    // What the server hands out is longer, and then shorter, than what was announced.
    let file = "/KyoSharkCode/SharkPaint/releases/download/v99.0.0/SharkPaint-99.0.0-Setup.exe".to_string();
    for body in [b"instalador y algo mas".to_vec(), b"inst".to_vec()] {
        routes.lock().unwrap().insert(file.clone(), body);
        assert!(update::download_installer(&http, &server, &release, &folder, |_, _| {}).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "nothing is left behind");
    }
    let _ = std::fs::remove_dir_all(&folder);
}
