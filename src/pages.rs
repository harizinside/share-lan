//! The recipient-facing web UI: HTML/CSS/JS straight from `assets/`, embedded in the binary.

use crate::i18n;
use crate::mounts;
use crate::state::AppState;

const CSS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/app.css"));
const JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/app.js"));
const SHELL: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/shell.html"));
const UPLOAD_BAR: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/upload.html"));
const ERROR_PAGE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/error.html"));
const LOGIN_PAGE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/login.html"));

/// Escape text for HTML, the way Python's `html.escape(quote=True)` does.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

/// JSON for embedding in a `<script>` block - `</` is escaped so a translation
/// can never close the script tag.
fn json_for_script(value: &serde_json::Value) -> String {
    value.to_string().replace("</", "<\\/")
}

pub fn login_page(err: &str, nxt: &str, lang: &str) -> String {
    let langs = i18n::langs();
    LOGIN_PAGE
        .replace("__CSS__", CSS)
        .replace(
            "__LANGS_JSON__",
            &serde_json::to_string(&langs).unwrap_or_default(),
        )
        .replace(
            "__LANG_HIDDEN__",
            if langs.len() > 1 { "" } else { "hidden" },
        )
        .replace("__LANG__", lang)
        .replace("__LANG_UPPER__", &lang.to_uppercase())
        .replace(
            "__LANG_TITLE__",
            &escape(&i18n::t("header.lang_title", lang)),
        )
        .replace("__TITLE__", &escape(&i18n::t("login.title", lang)))
        .replace("__HEADING__", &escape(&i18n::t("login.heading", lang)))
        .replace("__SUBTEXT__", &escape(&i18n::t("login.subtext", lang)))
        .replace(
            "__INPUT_ARIA__",
            &escape(&i18n::t("login.input_aria", lang)),
        )
        .replace("__SUBMIT__", &escape(&i18n::t("login.submit", lang)))
        .replace("__NEXT__", &escape(nxt))
        .replace(
            "__ERR__",
            &if err.is_empty() {
                String::new()
            } else {
                format!("<div class=\"err\">{}</div>", escape(err))
            },
        )
}

pub fn error_page(code: u16, msg: &str, back: &str) -> String {
    ERROR_PAGE
        .replace("__CODE__", &code.to_string())
        .replace("__MSG__", &escape(msg))
        .replace("__BACK__", &escape(back))
}

pub fn page_html(state: &AppState, lang: &str) -> String {
    let initial_path = state.read(|inner| inner.initial_path.clone());
    let initial_target = mounts::resolve(state, &initial_path).unwrap_or_default();
    let cfg = serde_json::json!({
        "initial": initial_path,
        "code": state.read(|inner| inner.code.clone()),
        "canUpload": mounts::can_upload_here(state, initial_target.as_deref()),
        // Image thumbnails are built in; PDF thumbnails and Office previews are not.
        "thumbs": true,
        "pdfThumbs": false,
        "preview": false,
        "singleRoot": state.read(|inner| inner.single_root),
        "lang": lang,
        "langs": i18n::langs(),
    });
    let title = {
        let mounts = state.read(|inner| inner.mounts.clone());
        if mounts.len() == 1 {
            mounts[0].0.clone()
        } else {
            "share·lan".to_string()
        }
    };
    let script = JS
        .replace("__CFG__", &json_for_script(&cfg))
        .replace("__STRINGS__", &json_for_script(&i18n::flat_table()));
    SHELL
        .replace("__LANG__", lang)
        .replace("__CSS__", CSS)
        .replace("__JS__", &script)
        .replace("__TITLE__", &escape(&title))
        .replace("__CODE__", &escape(&state.read(|inner| inner.code.clone())))
        .replace("__UPLOAD__", UPLOAD_BAR) // always present, hidden via JS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_covers_the_dangerous_characters() {
        assert_eq!(
            escape("<a href=\"x\">&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#x27;&lt;/a&gt;"
        );
    }

    #[test]
    fn login_page_fills_in_the_placeholders() {
        let page = login_page("nope", "/", "en");
        assert!(!page.contains("__CSS__"));
        assert!(!page.contains("__LANG__"));
        assert!(page.contains("nope"));
        assert!(page.contains("class=\"err\""));
    }

    #[test]
    fn error_page_shows_the_code_and_the_message() {
        let page = error_page(404, "not found", "back");
        assert!(page.contains("404"));
        assert!(page.contains("not found"));
        assert!(!page.contains("__CODE__"));
    }
}
