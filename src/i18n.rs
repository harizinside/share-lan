//! Translation table for the recipient-facing web UI (English default, other languages optional).
//!
//! The locale files are embedded in the binary at build time - dropping a new
//! `assets/locales/<code>.json` in adds a language with no code change.

use std::collections::HashMap;
use std::sync::LazyLock;

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

pub const DEFAULT_LANG: &str = "en";

static TABLE: LazyLock<HashMap<String, HashMap<String, String>>> = LazyLock::new(|| {
    let mut table = HashMap::new();
    for (code, json) in LOCALES {
        let map: HashMap<String, String> = serde_json::from_str(json).unwrap_or_default();
        table.insert((*code).to_string(), map);
    }
    table
});

/// The language codes that are available, in the order they should be offered.
pub fn langs() -> Vec<&'static str> {
    LOCALES.iter().map(|(code, _)| *code).collect()
}

/// Look a key up in the given language, falling back to English, then to the key itself.
pub fn t(key: &str, lang: &str) -> String {
    t_with(key, lang, &[])
}

/// Same as [`t`], but replaces `{placeholder}` markers with the given values.
pub fn t_with(key: &str, lang: &str, vars: &[(&str, &str)]) -> String {
    let english = TABLE.get(DEFAULT_LANG);
    let mut out = TABLE
        .get(lang)
        .and_then(|m| m.get(key))
        .or_else(|| english.and_then(|m| m.get(key)))
        .cloned()
        .unwrap_or_else(|| key.to_string());
    for (name, value) in vars {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Parse the `sl_lang` cookie out of a raw Cookie header; default to English.
pub fn get_lang(cookie: Option<&str>) -> &'static str {
    let Some(header) = cookie else {
        return DEFAULT_LANG;
    };
    for part in header.split(';') {
        let (name, value) = part.trim().split_once('=').unwrap_or((part.trim(), ""));
        if name.trim() == "sl_lang" {
            let value = value.trim();
            if let Some((code, _)) = LOCALES.iter().find(|(c, _)| *c == value) {
                return code;
            }
        }
    }
    DEFAULT_LANG
}

/// The whole table, for embedding into the page as JSON.
pub fn flat_table() -> serde_json::Value {
    let mut root = serde_json::Map::new();
    for (code, json) in LOCALES {
        let value: serde_json::Value =
            serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
        root.insert((*code).to_string(), value);
    }
    serde_json::Value::Object(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_complete_and_the_default() {
        assert!(langs().contains(&"en"));
        assert_eq!(get_lang(None), "en");
        assert_eq!(get_lang(Some("sl_lang=zz")), "en");
    }

    #[test]
    fn language_cookie_is_honoured() {
        assert_eq!(get_lang(Some("sl_lang=id")), "id");
        assert_eq!(get_lang(Some("other=1; sl_lang=id; x=2")), "id");
    }

    #[test]
    fn unknown_key_falls_back_to_itself() {
        assert_eq!(t("no.such.key", "en"), "no.such.key");
        assert_eq!(t("no.such.key", "id"), "no.such.key");
    }

    #[test]
    fn english_covers_every_key_used_by_any_locale() {
        let table = flat_table();
        let english = table[DEFAULT_LANG].as_object().unwrap();
        for (code, translations) in table.as_object().unwrap() {
            for key in translations.as_object().unwrap().keys() {
                assert!(
                    english.contains_key(key),
                    "{code} uses {key}, which English lacks"
                );
            }
        }
    }

    #[test]
    fn placeholders_are_filled_in() {
        let out = t_with("login.too_many_attempts", "en", &[("sec", "42")]);
        assert!(out.contains("42"), "{out}");
    }
}
