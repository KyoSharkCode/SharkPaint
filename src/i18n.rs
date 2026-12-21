//! The language of the interface: Spanish or English.
//!
//! Every text is written where it is used, in both languages: `tr("Abrir", "Open")`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Spanish,
    English,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn language() -> Language {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Language::English
    } else {
        Language::Spanish
    }
}

pub fn set_language(language: Language) {
    CURRENT.store((language == Language::English) as u8, Ordering::Relaxed);
}

/// The text in the current language.
pub fn tr<'a>(spanish: &'a str, english: &'a str) -> &'a str {
    match language() {
        Language::Spanish => spanish,
        Language::English => english,
    }
}

/// Like [`tr`], putting each of `values` in place of the next `{}`.
pub fn trf(spanish: &str, english: &str, values: &[&str]) -> String {
    let mut text = String::new();
    let mut values = values.iter();
    let mut rest = tr(spanish, english);
    while let Some(at) = rest.find("{}") {
        text.push_str(&rest[..at]);
        text.push_str(values.next().copied().unwrap_or(""));
        rest = &rest[at + 2..];
    }
    text + rest
}

/// A text with values in it, in the current language: `format!` with the text
/// written twice, `trfmt!("Capa {n}", "Layer {n}")`. Both texts take the same
/// values, so each is checked when compiling.
#[macro_export]
macro_rules! trfmt {
    ($spanish:literal, $english:literal $(, $value:expr)* $(,)?) => {
        match $crate::i18n::language() {
            $crate::i18n::Language::Spanish => format!($spanish $(, $value)*),
            $crate::i18n::Language::English => format!($english $(, $value)*),
        }
    };
}

/// The language of the system: Spanish if Windows is in Spanish, English otherwise.
pub fn system_language() -> Language {
    #[cfg(windows)]
    let spanish = {
        // The low ten bits of a language identifier are the language itself.
        const LANG_SPANISH: u16 = 0x0A;
        // SAFETY: a call without arguments that only reads a setting.
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        id & 0x3FF == LANG_SPANISH
    };
    #[cfg(not(windows))]
    let spanish = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .is_none_or(|value| value.starts_with("es") || value == "C" || value == "POSIX" || value.starts_with("C."));
    if spanish {
        Language::Spanish
    } else {
        Language::English
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_blanks_in_order() {
        assert_eq!(trf("{} de {} MB", "{} of {} MB", &["1,0", "2,0"]), "1,0 de 2,0 MB");
        assert_eq!(trf("Sin huecos", "No blanks", &["x"]), "Sin huecos");
        assert_eq!(trf("Falta {} y {}", "", &["uno"]), "Falta uno y ");
        // Both languages in one test: the language is shared by the whole process.
        let (layers, name) = (3, "Tinta");
        assert_eq!(trfmt!("{layers} capas en «{}»", "{layers} layers in “{}”", name), "3 capas en «Tinta»");
        set_language(Language::English);
        assert_eq!(tr("Abrir", "Open"), "Open");
        assert_eq!(trfmt!("{layers} capas en «{}»", "{layers} layers in “{}”", name), "3 layers in “Tinta”");
        set_language(Language::Spanish);
        assert_eq!(tr("Abrir", "Open"), "Abrir");
    }
}
