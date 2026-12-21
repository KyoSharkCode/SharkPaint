//! Talking to the internet: small text requests and verified downloads. SharkPaint
//! only does it to look for its own new versions (see `update`).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::i18n::{tr, trf};

/// An HTTP client that identifies itself as SharkPaint.
#[derive(Clone)]
pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .user_agent(concat!("SharkPaint/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .new_agent();
        Http { agent }
    }

    fn get(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
        let response = self.agent.get(url).call().map_err(|_| no_connection())?;
        match response.status().as_u16() {
            200 => Ok(response),
            403 | 429 => Err(tr(
                "GitHub pide esperar un rato antes de volver a preguntar. Inténtalo más tarde.",
                "GitHub asks to wait a while before asking again. Try later.",
            )
            .into()),
            code => Err(trf("El servidor respondió con un error ({}).", "The server answered with an error ({}).", &[&code.to_string()])),
        }
    }

    /// A small text document (the JSON of a release). Anything over `limit` bytes is refused.
    pub fn get_text(&self, url: &str, limit: u64) -> Result<String, String> {
        let mut response = self.get(url)?;
        response.body_mut().with_config().limit(limit).read_to_string().map_err(|_| no_connection())
    }

    /// Downloads `url` to `destination`, which must end up with exactly `size` bytes
    /// and this SHA-256, telling `progress` the bytes received so far. The data goes
    /// to a `.parcial` file first, so a file with the final name is always complete
    /// and verified.
    pub fn download(&self, url: &str, destination: &Path, size: u64, sha256: &str, mut progress: impl FnMut(u64)) -> Result<(), String> {
        let disk = |error: std::io::Error| trf("No se pudo guardar la descarga: {}", "Could not save the download: {}", &[&error.to_string()]);
        let corrupt = |detail: &str| trf("La descarga no es correcta ({}). Inténtalo de nuevo.", "The download is not right ({}). Try again.", &[detail]);
        if let Some(folder) = destination.parent() {
            fs::create_dir_all(folder).map_err(disk)?;
        }
        let partial = with_suffix(destination, ".parcial");
        let result = (|| {
            let response = self.get(url)?;
            let mut reader = response.into_body().into_with_config().limit(size.saturating_add(1)).reader();
            let mut file = fs::File::create(&partial).map_err(disk)?;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 256 * 1024];
            let mut received = 0u64;
            loop {
                let count = reader.read(&mut buffer).map_err(|_| no_connection())?;
                if count == 0 {
                    break;
                }
                received += count as u64;
                if received > size {
                    return Err(corrupt(tr("pesa más de lo anunciado", "it is bigger than announced")));
                }
                hasher.update(&buffer[..count]);
                file.write_all(&buffer[..count]).map_err(disk)?;
                progress(received);
            }
            file.flush().map_err(disk)?;
            if received != size {
                return Err(corrupt(tr("está incompleta", "it is incomplete")));
            }
            if !hex(&hasher.finalize()).eq_ignore_ascii_case(sha256) {
                return Err(corrupt(tr("su huella no coincide", "its fingerprint does not match")));
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                let _ = fs::remove_file(destination);
                fs::rename(&partial, destination).map_err(disk)
            }
            Err(error) => {
                let _ = fs::remove_file(&partial);
                Err(error)
            }
        }
    }
}

fn no_connection() -> String {
    tr("No se pudo conectar. ¿Hay conexión a internet?", "Could not connect. Is there an internet connection?").into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// SHA-256 of some bytes, in lowercase hexadecimal.
pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// SHA-256 of a file, read in pieces; `None` if it cannot be read.
pub fn file_sha256(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let count = file.read(&mut buffer).ok()?;
        if count == 0 {
            return Some(hex(&hasher.finalize()));
        }
        hasher.update(&buffer[..count]);
    }
}

/// `C:\x\Setup.exe` + `.parcial` → `C:\x\Setup.exe.parcial`.
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
