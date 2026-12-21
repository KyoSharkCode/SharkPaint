//! Preferences kept between sessions, and where recovery files live.
//!
//! Stored as `clave=valor` lines in `ajustes.txt` inside SharkPaint's data
//! folder: `%APPDATA%\KyoSumiVT\SharkPaint` on Windows, where every Shark app
//! keeps its own.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use sharkpaint::i18n::{self, Language};

/// Minutes between automatic saves of the project unless the user says otherwise.
pub const DEFAULT_AUTOSAVE_MINUTES: u32 = 5;

/// The language the user chose for the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LanguageChoice {
    /// The one of the system.
    #[default]
    Auto,
    Spanish,
    English,
}

impl LanguageChoice {
    pub fn language(self) -> Language {
        match self {
            LanguageChoice::Auto => i18n::system_language(),
            LanguageChoice::Spanish => Language::Spanish,
            LanguageChoice::English => Language::English,
        }
    }

    fn code(self) -> &'static str {
        match self {
            LanguageChoice::Auto => "auto",
            LanguageChoice::Spanish => "es",
            LanguageChoice::English => "en",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The language of the interface.
    pub language: LanguageChoice,
    /// Colours the user saved.
    pub palette: Vec<[u8; 3]>,
    /// Colours used lately, most recent first.
    pub recent: Vec<[u8; 3]>,
    /// Tool identifier and the name of its shortcut key.
    pub tool_keys: Vec<(String, String)>,
    /// Minutes between automatic saves of the project to its own file; zero
    /// switches them off.
    pub autosave_minutes: u32,
    /// The colour panel is folded away, leaving its tabs.
    pub fold_color: bool,
    /// The settings of the layer in hand are folded away.
    pub fold_properties: bool,
    /// Ask GitHub for the latest version every time SharkPaint opens.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: LanguageChoice::Auto,
            palette: Vec::new(),
            recent: Vec::new(),
            tool_keys: Vec::new(),
            autosave_minutes: DEFAULT_AUTOSAVE_MINUTES,
            fold_color: false,
            fold_properties: false,
            check_updates: true,
        }
    }
}

/// The folder the Shark apps share under `%APPDATA%`, one subfolder each.
const DATA_FOLDER: &str = "KyoSumiVT";
const APP_FOLDER: &str = "SharkPaint";

/// SharkPaint's own folder for settings, brushes and the recovery copy,
/// created on demand. Which folder it is gets decided once, the first time it
/// is asked for: see [`settle`].
pub fn config_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    let dir = DIR
        .get_or_init(|| {
            let base = if cfg!(windows) {
                std::env::var_os("APPDATA").map(PathBuf::from)
            } else {
                std::env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            }?;
            Some(settle(&base.join(APP_FOLDER), &base.join(DATA_FOLDER).join(APP_FOLDER)))
        })
        .clone()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Versions before 0.2.1 kept their folder straight in `%APPDATA%`. Brings
/// `old` to `new` with everything in it (settings, brushes, imported tips and
/// the recovery copy) and returns the folder to use.
///
/// Nothing is ever lost on the way: `new` is left alone if it already exists;
/// the folder is moved whole when it can be; otherwise it is copied, and `old`
/// stays where it was. If not even the copy can be finished, `old` goes on
/// being the folder for this session and the move is tried again next time.
fn settle(old: &Path, new: &Path) -> PathBuf {
    if new.exists() || !old.is_dir() {
        return new.to_path_buf();
    }
    if let Some(parent) = new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::rename(old, new).is_ok() {
        return new.to_path_buf();
    }
    // Copied beside its place first, so a copy cut short is never taken for
    // the real folder.
    let partial = new.with_extension("mudanza");
    let _ = std::fs::remove_dir_all(&partial);
    if copy_folder(old, &partial).is_ok() && std::fs::rename(&partial, new).is_ok() {
        return new.to_path_buf();
    }
    let _ = std::fs::remove_dir_all(&partial);
    old.to_path_buf()
}

/// Copies a folder and all that is in it.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Where the drawing is saved automatically, to recover it after a crash.
/// Where the installer of a new version is downloaded, until it is used.
pub fn update_folder() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("actualizacion"))
}

pub fn recovery_path() -> Option<PathBuf> {
    Some(config_dir()?.join("recuperacion.spaint"))
}

fn colors_to_text(colors: &[[u8; 3]]) -> String {
    colors.iter().map(|c| format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])).collect::<Vec<_>>().join(",")
}

fn colors_from_text(text: &str) -> Vec<[u8; 3]> {
    text.split(',')
        .filter_map(|hex| {
            let value = u32::from_str_radix(hex.trim(), 16).ok().filter(|_| hex.trim().len() == 6)?;
            Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
        })
        .collect()
}

impl Settings {
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "paleta={}\nrecientes={}\nautoguardado={}\nplegado.color={}\nplegado.propiedades={}\n",
            colors_to_text(&self.palette),
            colors_to_text(&self.recent),
            self.autosave_minutes,
            self.fold_color,
            self.fold_properties
        );
        text.push_str(&format!("idioma={}\n", self.language.code()));
        text.push_str(&format!("actualizaciones={}\n", self.check_updates));
        for (tool, key) in &self.tool_keys {
            text.push_str(&format!("tecla.{tool}={key}\n"));
        }
        text
    }

    /// Reads settings, ignoring lines it does not understand.
    pub fn from_text(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key.trim() {
                "paleta" => settings.palette = colors_from_text(value),
                "recientes" => settings.recent = colors_from_text(value),
                "autoguardado" => {
                    if let Ok(minutes) = value.trim().parse::<u32>() {
                        settings.autosave_minutes = minutes.min(120);
                    }
                }
                "idioma" => {
                    settings.language = match value.trim() {
                        "es" => LanguageChoice::Spanish,
                        "en" => LanguageChoice::English,
                        _ => LanguageChoice::Auto,
                    }
                }
                "plegado.color" => settings.fold_color = value.trim() == "true",
                "plegado.propiedades" => settings.fold_properties = value.trim() == "true",
                // On unless it was switched off.
                "actualizaciones" => settings.check_updates = value.trim() != "false",
                key => {
                    if let Some(tool) = key.strip_prefix("tecla.") {
                        settings.tool_keys.push((tool.to_owned(), value.trim().to_owned()));
                    }
                }
            }
        }
        settings
    }

    pub fn load() -> Settings {
        config_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("ajustes.txt")).ok())
            .map(|text| Settings::from_text(&text))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(dir) = config_dir() {
            let _ = std::fs::write(dir.join("ajustes.txt"), self.to_text());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_tolerate_junk() {
        let settings = Settings {
            language: LanguageChoice::English,
            palette: vec![[255, 0, 128], [1, 2, 3]],
            recent: vec![[0, 0, 0]],
            tool_keys: vec![("pincel".into(), "B".into()), ("borrador".into(), "X".into())],
            autosave_minutes: 10,
            fold_color: true,
            fold_properties: false,
            check_updates: false,
        };
        assert_eq!(Settings::from_text(&settings.to_text()), settings);
        let messy = "paleta=ff0080,zzzzzz,12\nalgo raro\notra=cosa\ntecla.pincel= Q \n";
        let read = Settings::from_text(messy);
        assert_eq!(read.palette, vec![[255, 0, 128]]);
        assert_eq!(read.tool_keys, vec![("pincel".to_owned(), "Q".to_owned())]);
        assert!(Settings::from_text("").palette.is_empty());
        // Automatic saving is on unless switched off, and nonsense leaves it be.
        assert_eq!(Settings::from_text("").autosave_minutes, DEFAULT_AUTOSAVE_MINUTES);
        assert_eq!(Settings::from_text("autoguardado=0\n").autosave_minutes, 0);
        assert_eq!(Settings::from_text("autoguardado=pronto\n").autosave_minutes, DEFAULT_AUTOSAVE_MINUTES);
        // The language is the system's unless one was chosen.
        assert_eq!(Settings::from_text("").language, LanguageChoice::Auto);
        assert_eq!(Settings::from_text("idioma=es\n").language, LanguageChoice::Spanish);
        assert_eq!(Settings::from_text("idioma=klingon\n").language, LanguageChoice::Auto);
        // Panels are shown unless they were left folded.
        assert!(!Settings::from_text("").fold_color && !Settings::from_text("plegado.color=quizá\n").fold_color);
        assert!(Settings::from_text("plegado.propiedades=true\n").fold_properties);
        // New versions are looked for unless that was switched off.
        assert!(Settings::from_text("").check_updates && Settings::from_text("actualizaciones=quizá\n").check_updates);
        assert!(!Settings::from_text("actualizaciones=false\n").check_updates);
    }

    /// A folder of its own for one test, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sharkpaint-prueba-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// What a folder holds: each file's path within it and its contents.
    fn listing(dir: &Path) -> Vec<(String, Vec<u8>)> {
        fn walk(root: &Path, dir: &Path, found: &mut Vec<(String, Vec<u8>)>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                if entry.path().is_dir() {
                    walk(root, &entry.path(), found);
                } else {
                    let name = entry.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                    found.push((name, std::fs::read(entry.path()).unwrap()));
                }
            }
        }
        let mut found = Vec::new();
        walk(dir, dir, &mut found);
        found.sort();
        found
    }

    /// An old data folder as someone who has drawn for a while has it.
    fn used_folder(dir: &Path) {
        std::fs::create_dir_all(dir.join("puntas")).unwrap();
        std::fs::write(dir.join("ajustes.txt"), "paleta=ff0080\n").unwrap();
        std::fs::write(dir.join("pinceles.txt"), "pincel=Mi pincel\n").unwrap();
        std::fs::write(dir.join("puntas").join("hoja.png"), [1u8, 2, 3]).unwrap();
        std::fs::write(dir.join("recuperacion.spaint"), b"SHARKPNT").unwrap();
    }

    #[test]
    fn the_old_data_folder_moves_whole() {
        let base = scratch("mudanza");
        let (old, new) = (base.join("SharkPaint"), base.join("KyoSumiVT").join("SharkPaint"));
        used_folder(&old);
        let before = listing(&old);
        assert_eq!(before.len(), 4);
        assert_eq!(settle(&old, &new), new);
        assert_eq!(listing(&new), before);
        assert!(!old.exists());
        // A second start finds it already in place.
        assert_eq!(settle(&old, &new), new);
        assert_eq!(listing(&new), before);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_new_data_folder_is_never_overwritten() {
        let base = scratch("ambas");
        let (old, new) = (base.join("SharkPaint"), base.join("KyoSumiVT").join("SharkPaint"));
        used_folder(&old);
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("ajustes.txt"), "paleta=000000\n").unwrap();
        let (old_before, new_before) = (listing(&old), listing(&new));
        assert_eq!(settle(&old, &new), new);
        assert_eq!(listing(&old), old_before);
        assert_eq!(listing(&new), new_before);
        // With no folder at all, the new one is simply the place.
        let empty = scratch("ninguna");
        assert_eq!(settle(&empty.join("SharkPaint"), &empty.join("KyoSumiVT").join("SharkPaint")), empty.join("KyoSumiVT").join("SharkPaint"));
        let _ = std::fs::remove_dir_all(base);
        let _ = std::fs::remove_dir_all(empty);
    }

    #[test]
    fn a_folder_that_cannot_move_is_copied_or_kept() {
        let base = scratch("copia");
        let old = base.join("SharkPaint");
        used_folder(&old);
        let before = listing(&old);
        // The copy carries everything, subfolders included, and leaves the original.
        let copy = base.join("copia");
        copy_folder(&old, &copy).unwrap();
        assert_eq!(listing(&copy), before);
        assert_eq!(listing(&old), before);
        // Where the new folder cannot be made (a file stands in its way), the
        // old one stays in use, untouched.
        std::fs::write(base.join("KyoSumiVT"), b"no es una carpeta").unwrap();
        assert_eq!(settle(&old, &base.join("KyoSumiVT").join("SharkPaint")), old);
        assert_eq!(listing(&old), before);
        let _ = std::fs::remove_dir_all(base);
    }
}
