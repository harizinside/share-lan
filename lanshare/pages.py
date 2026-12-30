import html
import json
import os
from pathlib import Path

from . import i18n
from .mounts import Denied, Missing, can_upload_here, resolve
from .preview import HAVE_GROUPDOCS
from .state import ST
from .thumb import HAVE_PDF, HAVE_PIL


def _asset(name):
    """The web UI lives in the repo's assets/ folder so the Rust port and this
    Python version always render the exact same page."""
    for base in (Path(__file__).resolve().parent.parent, Path(__file__).resolve().parent):
        path = base / "assets" / name
        if path.exists():
            return path.read_text(encoding="utf-8")
    raise FileNotFoundError(name)


CSS = _asset("app.css")
JS = _asset("app.js")
SHELL = _asset("shell.html")
UPLOAD_BAR = _asset("upload.html")
ERROR_PAGE = _asset("error.html")
LOGIN_PAGE = _asset("login.html")


def login_page(err="", nxt="/", lang=i18n.DEFAULT_LANG):
    return (
        LOGIN_PAGE.replace("__CSS__", CSS)
        .replace("__LANGS_JSON__", json.dumps(list(i18n.LANGS)))
        .replace("__LANG_HIDDEN__", "" if len(i18n.LANGS) > 1 else "hidden")
        .replace("__LANG__", lang)
        .replace("__LANG_UPPER__", lang.upper())
        .replace("__LANG_TITLE__", html.escape(i18n.t("header.lang_title", lang)))
        .replace("__TITLE__", html.escape(i18n.t("login.title", lang)))
        .replace("__HEADING__", html.escape(i18n.t("login.heading", lang)))
        .replace("__SUBTEXT__", html.escape(i18n.t("login.subtext", lang)))
        .replace("__INPUT_ARIA__", html.escape(i18n.t("login.input_aria", lang), quote=True))
        .replace("__SUBMIT__", html.escape(i18n.t("login.submit", lang)))
        .replace("__NEXT__", html.escape(nxt, quote=True))
        .replace("__ERR__", f'<div class="err">{html.escape(err)}</div>' if err else "")
    )


def page_html(lang=i18n.DEFAULT_LANG):
    try:
        initial_target = resolve(ST.initial_path)
    except (Missing, Denied):
        initial_target = None
    cfg = {
        "initial": ST.initial_path,
        "code": ST.code,
        "canUpload": can_upload_here(initial_target),
        "thumbs": HAVE_PIL,
        "pdfThumbs": HAVE_PDF,
        "preview": HAVE_GROUPDOCS,
        "singleRoot": ST.single_root,
        "lang": lang,
        "langs": list(i18n.LANGS),
    }
    title = os.path.basename(next(iter(ST.mounts))) if len(ST.mounts) == 1 else "share·lan"
    return (
        SHELL.replace("__LANG__", lang)
        .replace("__CSS__", CSS)
        .replace(
            "__JS__",
            JS.replace("__CFG__", json.dumps(cfg)).replace(
                "__STRINGS__", json.dumps(i18n.flat_table())
            ),
        )
        .replace("__TITLE__", html.escape(title))
        .replace("__CODE__", html.escape(ST.code))
        .replace("__UPLOAD__", UPLOAD_BAR)  # always present, hidden via JS
    )
