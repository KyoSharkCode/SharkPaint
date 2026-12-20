//! Keeping SharkPaint up to date, as every Shark app does.
//!
//! The latest version is looked up in GitHub Releases. A new one comes as its
//! installer, checked against the SHA-256 GitHub gives for it (the asset's
//! `digest`), which then replaces SharkPaint and opens it again. Nothing is
//! downloaded until the user asks for it.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::i18n::{tr, trf};
use crate::net::{self, Http};
use crate::version;

pub const REPO: &str = "KyoSharkCode/SharkPaint";
/// Points SharkPaint to another server that answers like GitHub (tests and trials).
pub const SERVER_VAR: &str = "SHARKPAINT_SERVIDOR";

/// SharkPaint's installer is about 7 MB: anything far bigger is not it.
const INSTALLER_LIMIT: u64 = 256 * 1024 * 1024;
/// Arguments for SharkPaint's installer (Inno Setup) when it updates SharkPaint: its
/// progress window, no questions, and it opens SharkPaint again when it finishes.
pub const INSTALLER_ARGS: [&str; 4] = ["/SP-", "/SILENT", "/NOCANCEL", "/NORESTART"];
const TEXT_LIMIT: u64 = 1024 * 1024;

/// Where releases are looked up and where their files may come from.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    /// Releases API: `{api}/repos/{owner}/{repo}/releases/latest`.
    pub api: String,
    /// Files are only downloaded from addresses that start with `{downloads}/{owner}/{repo}/`.
    pub downloads: String,
}

impl Default for Server {
    fn default() -> Self {
        Server { api: "https://api.github.com".into(), downloads: "https://github.com".into() }
    }
}

impl Server {
    /// GitHub, unless [`SERVER_VAR`] names another server.
    pub fn from_env() -> Server {
        match std::env::var(SERVER_VAR) {
            Ok(server) if !server.trim().is_empty() => Server::single(server.trim()),
            _ => Server::default(),
        }
    }

    /// One server playing both roles, as the tests use.
    pub fn single(server: &str) -> Server {
        let server = server.trim_end_matches('/').to_string();
        Server { api: server.clone(), downloads: server }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// The SHA-256 GitHub gives for the file (`digest`), in lowercase.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    /// The page of the release on GitHub.
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }

    /// SharkPaint's installer for this version: `SharkPaint-X.Y.Z-Setup.exe`.
    pub fn installer(&self) -> Option<&Asset> {
        self.asset(&format!("SharkPaint-{}-Setup.exe", self.version))
    }
}

/// Reads the JSON of a GitHub release.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let unreadable = || tr("GitHub respondió algo que SharkPaint no entiende.", "GitHub answered something SharkPaint does not understand.").to_string();
    let value: Value = serde_json::from_str(json).map_err(|_| unreadable())?;
    let tag = value.get("tag_name").and_then(Value::as_str).ok_or_else(unreadable)?;
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .map(|assets| {
            assets
                .iter()
                .filter_map(|asset| {
                    let sha256 = asset
                        .get("digest")
                        .and_then(Value::as_str)
                        .and_then(|digest| digest.strip_prefix("sha256:"))
                        .filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_ascii_lowercase);
                    Some(Asset {
                        name: asset.get("name")?.as_str()?.to_string(),
                        url: asset.get("browser_download_url")?.as_str()?.to_string(),
                        size: asset.get("size")?.as_u64()?,
                        sha256,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version: version::display(tag).to_string(),
        page: value.get("html_url").and_then(Value::as_str).unwrap_or_default().to_string(),
        assets,
    })
}

/// The latest published release of SharkPaint.
pub fn latest(http: &Http, server: &Server) -> Result<Release, String> {
    let json = http.get_text(&format!("{}/repos/{REPO}/releases/latest", server.api), TEXT_LIMIT)?;
    parse_release(&json)
}

/// The new version of SharkPaint, if there is one.
pub fn new_version(http: &Http, server: &Server) -> Result<Option<Release>, String> {
    let release = latest(http, server)?;
    Ok(version::is_newer(&release.version, env!("CARGO_PKG_VERSION")).then_some(release))
}

/// Downloads the installer of `release` into `folder` and checks it, telling
/// `progress` the bytes received and the total. Returns where it is. An installer
/// already there and correct is not downloaded again.
pub fn download_installer(
    http: &Http,
    server: &Server,
    release: &Release,
    folder: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let page = || tr("Descárgala desde su página.", "Download it from its page.");
    let installer = release.installer().ok_or_else(|| {
        format!("{} {}", tr("Esta versión no trae instalador.", "This version has no installer."), page())
    })?;
    let allowed = format!("{}/{REPO}/releases/download/", server.downloads);
    if !installer.url.starts_with(&allowed) || installer.size == 0 || installer.size > INSTALLER_LIMIT {
        return Err(format!("{} {}", tr("El instalador no viene de donde debe.", "The installer does not come from where it should."), page()));
    }
    let sha256 = installer.sha256.as_deref().ok_or_else(|| {
        format!("{} {}", tr("Esta versión no se puede comprobar desde aquí.", "This version cannot be checked from here."), page())
    })?;
    let file = folder.join(&installer.name);
    if net::file_sha256(&file).as_deref() == Some(sha256) {
        return Ok(file);
    }
    progress(0, installer.size);
    http.download(&installer.url, &file, installer.size, sha256, |received| progress(received, installer.size))?;
    Ok(file)
}

/// Whether this SharkPaint was installed with its installer (the installer leaves its
/// uninstaller next to it). A portable copy, from the `.zip`, is updated by hand.
pub fn installed_copy(executable: &Path) -> bool {
    executable.parent().is_some_and(|folder| folder.join("unins000.exe").is_file())
}

/// Starts the installer to replace this SharkPaint, which must close right after.
pub fn start_installer(installer: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        return Err(tr("SharkPaint solo se puede instalar en Windows.", "SharkPaint can only be installed on Windows.").into());
    }
    std::process::Command::new(installer)
        .args(INSTALLER_ARGS)
        .spawn()
        .map(drop)
        .map_err(|error| trf("No se pudo abrir el instalador: {}", "Could not start the installer: {}", &[&error.to_string()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{
        "tag_name": "v0.3.0",
        "html_url": "https://github.com/KyoSharkCode/SharkPaint/releases/tag/v0.3.0",
        "assets": [
            {"name": "SharkPaint-0.3.0-Setup.exe", "browser_download_url": "https://github.com/x/SharkPaint-0.3.0-Setup.exe", "size": 1234},
            {"name": "roto"}
        ]
    }"#;

    #[test]
    fn reads_a_release() {
        let release = parse_release(RELEASE).unwrap();
        assert_eq!(release.version, "0.3.0");
        assert!(release.page.ends_with("/v0.3.0"));
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.asset("SharkPaint-0.3.0-Setup.exe").unwrap().size, 1234);
        assert!(parse_release("{}").is_err());
        assert!(parse_release("<html>").is_err());
    }

    #[test]
    fn reads_the_digest_and_finds_the_installer() {
        let hash = "AB".repeat(32);
        let json = format!(
            r#"{{"tag_name":"v0.3.0","assets":[
                {{"name":"SharkPaint-0.3.0-Setup.exe","browser_download_url":"https://github.com/a","size":5,"digest":"sha256:{hash}"}},
                {{"name":"SharkPaint-0.3.0-Windows.zip","browser_download_url":"https://github.com/b","size":6,"digest":"md5:{hash}"}},
                {{"name":"otro-Setup.exe","browser_download_url":"https://github.com/c","size":7,"digest":"sha256:corto"}}]}}"#
        );
        let release = parse_release(&json).unwrap();
        let installer = release.installer().unwrap();
        assert_eq!(installer.name, "SharkPaint-0.3.0-Setup.exe");
        assert_eq!(installer.sha256.as_deref(), Some(hash.to_ascii_lowercase().as_str()));
        assert_eq!(release.asset("SharkPaint-0.3.0-Windows.zip").unwrap().sha256, None);
        assert_eq!(release.asset("otro-Setup.exe").unwrap().sha256, None);
    }

    #[test]
    fn only_an_installed_copy_updates_itself() {
        let folder = std::env::temp_dir().join(format!("sharkpaint-instalada-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("SharkPaint.exe");
        assert!(!installed_copy(&exe), "a portable copy has no uninstaller");
        std::fs::write(folder.join("unins000.exe"), b"x").unwrap();
        assert!(installed_copy(&exe));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
