//! The HTTP layer: routing, auth, Range requests, ZIP delivery and uploads.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::Router;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::auth;
use crate::fmt::{self, human, C};
use crate::i18n;
use crate::mounts::{self, ResolveErr};
use crate::pages;
use crate::qr;
use crate::state::{AppState, CHUNK, SESSION_TTL};
use crate::thumb;
use crate::ziputil::{self, Step, ZipPlan};

pub type Shared = Arc<AppState>;

/// Everything is percent-encoded except letters, digits and these characters.
fn quote_set() -> &'static percent_encoding::AsciiSet {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC};
    static SET: std::sync::LazyLock<AsciiSet> = std::sync::LazyLock::new(|| {
        NON_ALPHANUMERIC
            .remove(b'_')
            .remove(b'.')
            .remove(b'-')
            .remove(b'~')
            .remove(b'/')
    });
    &SET
}

pub fn quote(text: &str) -> String {
    percent_encoding::utf8_percent_encode(text, quote_set()).to_string()
}

/// Parse a query string or form body:
/// blank values are dropped, `+` means a space.
pub fn parse_query(query: &str) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = match part.split_once('=') {
            Some((k, v)) => (k, v),
            None => (part, ""),
        };
        let key = decode_form(key);
        let value = decode_form(value);
        if value.is_empty() {
            continue;
        }
        out.entry(key).or_default().push(value);
    }
    out
}

fn decode_form(text: &str) -> String {
    let plus = text.replace('+', " ");
    percent_encoding::percent_decode_str(&plus)
        .decode_utf8_lossy()
        .into_owned()
}

fn qget(query: &HashMap<String, Vec<String>>, key: &str) -> String {
    query
        .get(key)
        .and_then(|values| values.first())
        .cloned()
        .unwrap_or_default()
}

/// What a `Range` header asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeSpec {
    /// No usable Range header - send the whole thing.
    None,
    /// The client asked for something we won't do (multi-range, garbage) - send it all.
    Full,
    /// The range is past the end of the file - 416.
    Unsat,
    Bytes(u64, u64),
}

pub fn parse_range(header: Option<&str>, size: u64) -> RangeSpec {
    let Some(header) = header else {
        return RangeSpec::None;
    };
    let header = header.trim();
    let Some(spec) = header.strip_prefix("bytes=") else {
        return RangeSpec::None;
    };
    let spec = spec.trim();
    if spec.contains(',') {
        // multi-range: sending the full body is valid, browsers never ask for this
        return RangeSpec::Full;
    }
    let Some((lo_s, hi_s)) = spec.split_once('-') else {
        return RangeSpec::Full;
    };
    let (lo, hi): (i64, i64) = if lo_s.trim().is_empty() {
        let Ok(n) = hi_s.trim().parse::<i64>() else {
            return RangeSpec::Full;
        };
        if n <= 0 {
            return RangeSpec::Full;
        }
        ((size as i64 - n).max(0), size as i64 - 1)
    } else {
        let Ok(lo) = lo_s.trim().parse::<i64>() else {
            return RangeSpec::Full;
        };
        let hi = if hi_s.trim().is_empty() {
            size as i64 - 1
        } else {
            let Ok(hi) = hi_s.trim().parse::<i64>() else {
                return RangeSpec::Full;
            };
            hi
        };
        (lo, hi)
    };
    if lo < 0 || lo as u64 >= size {
        return RangeSpec::Unsat;
    }
    let hi = hi.min(size as i64 - 1);
    if hi < lo {
        return RangeSpec::Full;
    }
    RangeSpec::Bytes(lo as u64, hi as u64)
}

/// Everything a handler needs to know about the request.
struct Req {
    lang: &'static str,
    cookie: Option<String>,
    ip: String,
    path: String,
    /// The path plus the raw query string - where to go back to after logging in.
    target: String,
    query: HashMap<String, Vec<String>>,
    range: Option<String>,
    host: Option<String>,
    content_length: Option<u64>,
    cookie_out: Option<String>,
}

impl Req {
    fn qget(&self, key: &str) -> String {
        qget(&self.query, key)
    }

    fn session_cookie(&self) -> String {
        for part in self.cookie.as_deref().unwrap_or("").split(';') {
            let (name, value) = part.trim().split_once('=').unwrap_or((part.trim(), ""));
            if name == crate::state::APP {
                return value.to_string();
            }
        }
        String::new()
    }

    /// True when the caller is allowed in. A new session token is stashed when a
    /// correct code was passed in the URL.
    fn authed(&mut self, state: &AppState) -> bool {
        if auth::valid_session(state, &self.session_cookie()) {
            return true;
        }
        let code = self.qget("code");
        if !code.is_empty() && auth::check_code(state, &self.ip, &code) {
            self.cookie_out = Some(auth::new_session(state));
            return true;
        }
        false
    }
}

fn build_req(headers: &HeaderMap, uri: &axum::http::Uri, ip: SocketAddr) -> Req {
    let cookie = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let lang = i18n::get_lang(cookie.as_deref());
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let content_length = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    Req {
        lang,
        cookie,
        ip: ip.ip().to_string(),
        path: uri.path().to_string(),
        target: uri
            .path_and_query()
            .map(|pq| pq.as_str().to_string())
            .unwrap_or_else(|| "/".to_string()),
        query: parse_query(uri.query().unwrap_or("")),
        range,
        host,
        content_length,
        cookie_out: None,
    }
}

fn set_cookie(headers: &mut axum::http::HeaderMap, token: &str) {
    let value = format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        crate::state::APP,
        token,
        SESSION_TTL
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        headers.insert(header::SET_COOKIE, value);
    }
}

fn html(status: StatusCode, body: String, req: &Req) -> Response {
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8");
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    response
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn text(status: StatusCode, body: String, ctype: &str, req: &Req) -> Response {
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, ctype);
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    response
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn json(status: StatusCode, value: &serde_json::Value, req: &Req) -> Response {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    text(status, body, "application/json; charset=utf-8", req)
}

/// The error page (or a JSON error for the API routes).
fn fail(req: &Req, status: StatusCode, key: &str) -> Response {
    let msg = i18n::t(key, req.lang);
    if req.path.starts_with("/api/") {
        return json(status, &serde_json::json!({ "error": msg }), req);
    }
    let back = i18n::t("error.back_link", req.lang);
    html(status, pages::error_page(status.as_u16(), &msg, &back), req)
}

fn fail_with(req: &Req, status: StatusCode, key: &str, vars: &[(&str, &str)]) -> Response {
    let msg = i18n::t_with(key, req.lang, vars);
    if req.path.starts_with("/api/") {
        return json(status, &serde_json::json!({ "error": msg }), req);
    }
    let back = i18n::t("error.back_link", req.lang);
    html(status, pages::error_page(status.as_u16(), &msg, &back), req)
}

/// Where to go after logging in. Only a path on this server is accepted: `//host` would
/// leave the site, and control characters can't be put in a header.
fn safe_next(next: &str) -> &str {
    let local = next.starts_with('/') && !next.starts_with("//") && !next.starts_with("/\\");
    if local && !next.chars().any(char::is_control) {
        next
    } else {
        "/"
    }
}

fn redirect(req: &Req, location: &str) -> Response {
    // Never trust the caller here: an invalid header value would make the builder fail.
    let location = HeaderValue::from_bytes(location.as_bytes())
        .unwrap_or_else(|_| HeaderValue::from_static("/"));
    let mut response = Response::builder()
        .status(StatusCode::FOUND)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::LOCATION, location);
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    response
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// The unauthenticated fall-through: API routes get a 401, pages get sent to the login.
fn unauthorized(req: &Req) -> Response {
    if req.path.starts_with("/api/") {
        return fail(req, StatusCode::UNAUTHORIZED, "error.code_required");
    }
    let next = quote(&req.target);
    redirect(req, &format!("/login?next={next}"))
}

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/login", get(login_page).post(login_submit))
        .route("/api/list", get(api_list))
        .route("/api/rev", get(api_rev))
        .route("/api/zipinfo", get(api_zipinfo))
        .route("/api/hash", get(api_hash))
        .route("/dl", get(serve_file))
        .route("/zip", get(serve_zip))
        .route("/urls", get(serve_urls))
        .route("/sums", get(serve_sums))
        .route("/thumb", get(serve_thumb))
        .route("/preview", get(serve_preview))
        .route("/qr", get(serve_qr))
        .route("/up", put(upload))
        .route("/favicon.ico", get(favicon))
        .fallback(not_found)
        .with_state(state)
}

/// Run slow disk or CPU work (hashing, walking folders, thumbnails) without holding up
/// the other requests that share this worker thread.
fn blocking<R>(work: impl FnOnce() -> R) -> R {
    tokio::task::block_in_place(work)
}

// ------------------------------------------------------------------ pages

async fn index(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    // A code in the URL (from a QR scan) is swapped for a cookie right away and
    // dropped from the URL so it doesn't linger in a phone's browser history.
    if req.query.contains_key("code") {
        let mut keep: Vec<(String, String)> = Vec::new();
        for (key, values) in &req.query {
            if key == "code" {
                continue;
            }
            for value in values {
                keep.push((key.clone(), value.clone()));
            }
        }
        let tail = keep
            .iter()
            .map(|(k, v)| format!("{}={}", quote(k), quote(v)))
            .collect::<Vec<_>>()
            .join("&");
        let location = if tail.is_empty() {
            "/".to_string()
        } else {
            format!("/?{tail}")
        };
        return redirect(&req, &location);
    }
    html(StatusCode::OK, pages::page_html(&state, req.lang), &req)
}

async fn login_page(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let req = build_req(&headers, &uri, ip);
    if auth::valid_session(&state, &req.session_cookie()) {
        return redirect(&req, "/");
    }
    let next = req.qget("next");
    let next = safe_next(&next);
    html(StatusCode::OK, pages::login_page("", next, req.lang), &req)
}

async fn login_submit(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    body: Bytes,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if req.path != "/login" {
        return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
    }
    let form = parse_query(&String::from_utf8_lossy(&body[..body.len().min(4096)]));
    let code = qget(&form, "code").trim().to_string();
    let next = qget(&form, "next");
    let next = safe_next(&next);
    let wait = auth::lock_left(&state, &req.ip);
    if wait > 0 {
        let msg = i18n::t_with(
            "login.too_many_attempts",
            req.lang,
            &[("sec", &wait.to_string())],
        );
        return html(
            StatusCode::TOO_MANY_REQUESTS,
            pages::login_page(&msg, next, req.lang),
            &req,
        );
    }
    if auth::check_code(&state, &req.ip, &code) {
        req.cookie_out = Some(auth::new_session(&state));
        return redirect(&req, next);
    }
    let left = auth::lock_left(&state, &req.ip);
    let msg = if left > 0 {
        i18n::t_with(
            "login.wrong_code_locked",
            req.lang,
            &[("sec", &left.to_string())],
        )
    } else {
        i18n::t("login.wrong_code_retry", req.lang)
    };
    html(
        StatusCode::UNAUTHORIZED,
        pages::login_page(&msg, next, req.lang),
        &req,
    )
}

async fn favicon() -> Response {
    Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header(header::CONTENT_TYPE, "image/x-icon")
        .body(Body::empty())
        .unwrap()
}

async fn not_found(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    fail(&req, StatusCode::NOT_FOUND, "error.not_found")
}

// ------------------------------------------------------------------ api

async fn api_rev(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let rev = state.read(|inner| inner.revision);
    json(StatusCode::OK, &serde_json::json!({ "rev": rev }), &req)
}

async fn api_list(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let entries = match blocking(|| mounts::list_entries(&state, &p, target.as_deref())) {
        Ok(entries) => entries,
        Err(_) => return fail(&req, StatusCode::NOT_FOUND, "error.folder_not_found"),
    };
    let cursor = req.qget("cursor").parse::<usize>().unwrap_or(0);
    let total = entries.len();
    let end = cursor.saturating_add(2000).min(total);
    let page: Vec<&mounts::Entry> = entries[cursor.min(total)..end].iter().collect();
    let next_cursor = if end < total { Some(end) } else { None };
    let mut parent = None;
    if !p.is_empty() {
        let value = match p.rsplit_once('/') {
            Some((head, _)) => head.to_string(),
            None => String::new(),
        };
        parent = if value.is_empty() && state.read(|inner| inner.single_root) {
            None
        } else {
            Some(value)
        };
    }
    let body = serde_json::json!({
        "path": p,
        "parent": parent,
        "total": total,
        "entries": page,
        "next_cursor": next_cursor,
        "rev": state.read(|inner| inner.revision),
        "can_upload": mounts::can_upload_here(&state, target.as_deref()),
        "single_root": state.read(|inner| inner.single_root),
        "shared_count": state.read(|inner| inner.mounts.len()),
    });
    json(StatusCode::OK, &body, &req)
}

async fn api_zipinfo(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    if let Some(path) = &target {
        if !path.is_dir() {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_a_folder");
        }
    }
    let (count, size, cut) = blocking(|| mounts::total_stats(&state, target.as_deref()));
    let resumable = !cut && size <= state.cfg.zip_resume_limit;
    json(
        StatusCode::OK,
        &serde_json::json!({
            "count": count,
            "size": size,
            "truncated": cut,
            "resumable": resumable,
        }),
        &req,
    )
}

async fn api_hash(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let Some(path) = target.filter(|p| p.is_file()) else {
        return fail(&req, StatusCode::NOT_FOUND, "error.not_a_file");
    };
    match blocking(|| thumb::sha256_of(&state, &path)) {
        Ok(digest) => json(
            StatusCode::OK,
            &serde_json::json!({ "sha256": digest }),
            &req,
        ),
        Err(_) => fail(&req, StatusCode::FORBIDDEN, "error.file_not_readable"),
    }
}

// ------------------------------------------------------------------ files

/// The file's content type, guessed from its name.
fn content_type(name: &str) -> String {
    mime_guess::from_path(name)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_string()
}

fn http_date(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|dt| dt.format("%a, %d %b %Y %H:%M:%S GMT").to_string())
        .unwrap_or_default()
}

fn is_inline(name: &str) -> bool {
    crate::state::inline_ext(&mounts::extension_of(name))
}

/// Serve a file, honouring `Range` requests.
async fn serve_file(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let Some(path) = target.filter(|p| p.is_file()) else {
        return fail(&req, StatusCode::NOT_FOUND, "error.file_not_found");
    };
    let Ok(meta) = std::fs::metadata(&path) else {
        return fail(&req, StatusCode::FORBIDDEN, "error.file_not_readable");
    };
    let size = meta.len();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let force_dl = req.qget("dl") == "1";
    let disposition = if force_dl || !is_inline(&name) {
        "attachment"
    } else {
        "inline"
    };

    let (status, start, length) = match parse_range(req.range.as_deref(), size) {
        RangeSpec::Unsat => {
            let mut response = Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_TYPE, "text/plain")
                .header(header::CONTENT_RANGE, format!("bytes */{size}"));
            let headers = response.headers_mut().unwrap();
            if let Some(token) = &req.cookie_out {
                set_cookie(headers, token);
            }
            return response.body(Body::empty()).unwrap();
        }
        RangeSpec::Bytes(lo, hi) => (StatusCode::PARTIAL_CONTENT, lo, hi - lo + 1),
        _ => (StatusCode::OK, 0, size),
    };

    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type(&name))
        .header(header::CONTENT_LENGTH, length)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(
            header::CONTENT_DISPOSITION,
            format!("{disposition}; filename*=UTF-8''{}", quote(&name)),
        )
        .header(header::LAST_MODIFIED, http_date(mtime));
    if status == StatusCode::PARTIAL_CONTENT {
        response = response.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{size}", start + length - 1),
        );
    }
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }

    let body = match file_body(&path, start, length).await {
        Ok(body) => body,
        Err(_) => return fail(&req, StatusCode::FORBIDDEN, "error.file_not_readable"),
    };
    let response = response.body(body).unwrap();
    fmt::log(&format!(
        "{} {} {} {}",
        C::dim(&format!("[{}]", req.ip)),
        name,
        C::ok(&status.as_u16().to_string()),
        human(length)
    ));
    response
}

/// How much of a file is read at a time. The 4 KB default of `ReaderStream` costs a
/// thread hop per 4 KB, which caps the download speed.
const READ_CHUNK: usize = 256 * 1024;

/// A byte range of a file as a streaming body.
async fn file_body(path: &Path, start: u64, length: u64) -> std::io::Result<Body> {
    let file = tokio::fs::File::open(path).await?;
    let mut file = file;
    file.seek(std::io::SeekFrom::Start(start)).await?;
    let limited = file.take(length);
    let stream = tokio_util::io::ReaderStream::with_capacity(limited, READ_CHUNK);
    Ok(Body::from_stream(stream))
}

/// The ZIP of a folder, or of a selection of items.
async fn serve_zip(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let paths: Vec<String> = req.query.get("p").cloned().unwrap_or_default();
    let paths = if paths.is_empty() {
        vec![String::new()]
    } else {
        paths
    };

    let (files, name, key): (Vec<(PathBuf, String)>, String, String) = if paths.len() > 1 {
        // a selection: multiple items, each wrapped in its own folder name
        let mut entries: Vec<(String, PathBuf)> = Vec::new();
        for pp in &paths {
            if pp.is_empty() {
                continue;
            }
            let Ok(Some(target)) = mounts::resolve(&state, pp) else {
                continue;
            };
            let text = target.to_string_lossy();
            let trimmed = text.trim_end_matches(['/', '\\']);
            let base = Path::new(trimmed)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| {
                    pp.rsplit('/')
                        .next()
                        .filter(|n| !n.is_empty())
                        .unwrap_or("item")
                        .to_string()
                });
            entries.push((base, target));
        }
        let mut files = Vec::new();
        for (base, target) in entries {
            files.extend(blocking(|| mounts::walk_files(&state, &target, &base)));
        }
        if files.is_empty() {
            return fail(&req, StatusCode::NOT_FOUND, "error.nothing_to_download");
        }
        let mut sorted: Vec<String> = paths.iter().filter(|p| !p.is_empty()).cloned().collect();
        sorted.sort();
        (
            files,
            i18n::t("zip.selection_name", req.lang),
            sorted.join("\u{0}"),
        )
    } else {
        let p = paths[0].clone();
        let target = match mounts::resolve(&state, &p) {
            Ok(target) => target,
            Err(ResolveErr::Missing) | Err(ResolveErr::Denied) => {
                return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
            }
        };
        let files = blocking(|| ziputil::zip_entries(&state, target.as_deref()));
        if files.is_empty() {
            return fail(&req, StatusCode::NOT_FOUND, "error.folder_empty");
        }
        (files, ziputil::zip_name(target.as_deref()), p)
    };

    let total: u64 = blocking(|| {
        files
            .iter()
            .map(|(path, _)| std::fs::metadata(path).map(|m| m.len()).unwrap_or(0))
            .sum()
    });
    let disposition = format!("attachment; filename*=UTF-8''{}", quote(&name));

    if total > state.cfg.zip_resume_limit {
        // Too large to pre-compute CRCs: stream instead, which means no resume.
        let stream = ziputil::stream_zip(files);
        let mut response = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/zip")
            .header(header::CONTENT_DISPOSITION, disposition);
        let headers = response.headers_mut().unwrap();
        if let Some(token) = &req.cookie_out {
            set_cookie(headers, token);
        }
        fmt::log(&format!(
            "{} {} {} streaming {}",
            C::dim(&format!("[{}]", req.ip)),
            name,
            C::ok("200"),
            human(total)
        ));
        return response
            .body(Body::from_stream(stream))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    let plan = match blocking(|| zip_plan(&state, &key, &files, total)) {
        Ok(plan) => plan,
        Err(_) => {
            return fail(
                &req,
                StatusCode::INTERNAL_SERVER_ERROR,
                "error.file_not_readable",
            )
        }
    };
    let zsize = plan.total;
    let (status, start, end) = match parse_range(req.range.as_deref(), zsize) {
        RangeSpec::Unsat => {
            let mut response = Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_TYPE, "text/plain")
                .header(header::CONTENT_RANGE, format!("bytes */{zsize}"));
            let headers = response.headers_mut().unwrap();
            if let Some(token) = &req.cookie_out {
                set_cookie(headers, token);
            }
            return response.body(Body::empty()).unwrap();
        }
        RangeSpec::Bytes(lo, hi) => (StatusCode::PARTIAL_CONTENT, lo, hi + 1),
        _ => (StatusCode::OK, 0, zsize),
    };

    let steps = ziputil::plan_steps(&plan, start, end);
    let stream = plan_stream(steps);
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_LENGTH, end - start)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, disposition);
    if status == StatusCode::PARTIAL_CONTENT {
        response = response.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{zsize}", end - 1),
        );
    }
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    fmt::log(&format!(
        "{} {} {} {} (resumable)",
        C::dim(&format!("[{}]", req.ip)),
        name,
        C::ok(&status.as_u16().to_string()),
        human(end - start)
    ));
    response
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// The planned ZIP, cached until the folder changes.
fn zip_plan(
    state: &AppState,
    key: &str,
    files: &[(PathBuf, String)],
    total: u64,
) -> Result<ZipPlan, std::io::Error> {
    let newest = files
        .iter()
        .filter_map(|(path, _)| {
            std::fs::metadata(path)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
        })
        .max()
        .unwrap_or(0);
    let sig = crate::state::ZipSig {
        count: files.len(),
        total,
        newest,
    };
    if let Some(hit) = state
        .caches
        .zip
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
    {
        if hit.0 == sig {
            return Ok(hit.1.clone());
        }
    }
    let plan = ziputil::build_zip_plan(state, files)?;
    state
        .caches
        .zip
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key.to_string(), (sig, plan.clone(), plan.total));
    Ok(plan)
}

/// The file changed while it was being sent - better to abort than send a corrupt ZIP.
#[derive(Debug)]
struct Changed(pub String);

impl std::fmt::Display for Changed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} changed mid-send", self.0)
    }
}

impl std::error::Error for Changed {}

fn plan_stream(
    steps: Vec<Step>,
) -> impl futures_core::Stream<Item = Result<Bytes, std::io::Error>> {
    async_stream::stream! {
        for step in steps {
            match step {
                Step::Bytes(bytes) => yield Ok(Bytes::from(bytes)),
                Step::File { path, offset, length, size, mtime } => {
                    // Checked twice: before and after sending. The second check catches a
                    // file that changed while the transfer was in progress.
                    if let Err(err) = check_unchanged(&path, size, mtime).await {
                        yield Err(err);
                        return;
                    }
                    let mut file = match tokio::fs::File::open(&path).await {
                        Ok(file) => file,
                        Err(err) => { yield Err(err); return; }
                    };
                    if let Err(err) = file.seek(std::io::SeekFrom::Start(offset)).await {
                        yield Err(err);
                        return;
                    }
                    let mut remaining = length;
                    let mut buf = vec![0u8; CHUNK];
                    while remaining > 0 {
                        let want = remaining.min(CHUNK as u64) as usize;
                        let read = match file.read(&mut buf[..want]).await {
                            Ok(0) => break,
                            Ok(n) => n,
                            Err(err) => { yield Err(err); return; }
                        };
                        remaining -= read as u64;
                        yield Ok(Bytes::copy_from_slice(&buf[..read]));
                    }
                    if let Err(err) = check_unchanged(&path, size, mtime).await {
                        yield Err(err);
                        return;
                    }
                }
            }
        }
    }
}

async fn check_unchanged(path: &Path, size: u64, mtime: i64) -> Result<(), std::io::Error> {
    let meta = std::fs::metadata(path)?;
    let current = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if meta.len() != size || current != mtime {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(std::io::Error::other(Changed(name)));
    }
    Ok(())
}

/// A plain list of download links, one per file.
async fn serve_urls(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let base = match &req.host {
        Some(host) => format!("http://{host}"),
        None => {
            let (host, port) = (state.cfg.host.clone(), state.read(|inner| inner.port));
            format!("http://{host}:{port}")
        }
    };
    let code = state.read(|inner| inner.code.clone());
    let mut lines = Vec::new();
    for (_, arc) in blocking(|| ziputil::zip_entries(&state, target.as_deref())) {
        let rel = if p.is_empty() {
            arc
        } else {
            format!("{p}/{arc}")
        };
        lines.push(format!(
            "{base}/dl?p={}&dl=1&code={code}",
            quote(&rel.replace('\\', "/"))
        ));
    }
    let body = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    text(StatusCode::OK, body, "text/plain; charset=utf-8", &req)
}

/// The SHA256 of every file, in the `sha256sum` format.
async fn serve_sums(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let out: Vec<String> = blocking(|| {
        ziputil::zip_entries(&state, target.as_deref())
            .into_iter()
            .filter_map(|(path, arc)| {
                let digest = thumb::sha256_of(&state, &path).ok()?;
                Some(format!("{digest}  {}", arc.replace('\\', "/")))
            })
            .collect()
    });
    let body = if out.is_empty() {
        String::new()
    } else {
        format!("{}\n", out.join("\n"))
    };
    let name = {
        let zip = ziputil::zip_name(target.as_deref());
        let stem = zip.strip_suffix(".zip").unwrap_or("share");
        format!(
            "{}.SHA256SUMS",
            if stem.is_empty() { "share" } else { stem }
        )
    };
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename*=UTF-8''{}", quote(&name)),
        );
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    response
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// A small preview image.
async fn serve_thumb(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let Some(path) = target.filter(|p| p.is_file()) else {
        return fail(&req, StatusCode::NOT_FOUND, "error.not_a_file");
    };
    let Some((data, ctype)) = blocking(|| thumb::make_thumb(&state, &path, 360)) else {
        return fail(&req, StatusCode::NOT_FOUND, "error.no_thumbnail");
    };
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ctype)
        .header(header::CACHE_CONTROL, "private, max-age=86400")
        .header(header::CONTENT_LENGTH, data.len());
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    response
        .body(Body::from(data))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// A document preview: the browser's own viewer for text, media and PDF.
async fn serve_preview(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
        }
        Err(ResolveErr::Denied) => {
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let Some(path) = target.filter(|p| p.is_file()) else {
        return fail(&req, StatusCode::NOT_FOUND, "error.not_a_file");
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = mounts::extension_of(&name);
    if matches!(ext.as_str(), ".txt" | ".md" | ".csv") || is_inline(&name) {
        return serve_file(State(state), ConnectInfo(ip), headers, uri).await;
    }
    fail(&req, StatusCode::NOT_FOUND, "error.no_preview_for_format")
}

/// The QR code of a URL.
async fn serve_qr(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    if !req.authed(&state) {
        return unauthorized(&req);
    }
    let u = req.qget("u");
    if u.is_empty() {
        return fail(&req, StatusCode::BAD_REQUEST, "error.missing_param_u");
    }
    let Some(svg) = qr::qr_svg(&u, 8) else {
        return fail(&req, StatusCode::BAD_REQUEST, "error.missing_param_u");
    };
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_LENGTH, svg.len());
    let headers = response.headers_mut().unwrap();
    if let Some(token) = &req.cookie_out {
        set_cookie(headers, token);
    }
    response
        .body(Body::from(svg))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

// ------------------------------------------------------------------ upload

async fn upload(
    State(state): State<Shared>,
    ConnectInfo(ip): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    body: Body,
) -> Response {
    let mut req = build_req(&headers, &uri, ip);
    let length = req.content_length;
    if !req.authed(&state) {
        drain(body, length).await;
        return unauthorized(&req);
    }
    if req.path != "/up" {
        drain(body, length).await;
        return fail(&req, StatusCode::NOT_FOUND, "error.not_found");
    }
    if state.cfg.read_only {
        drain(body, length).await;
        return fail(&req, StatusCode::FORBIDDEN, "error.upload_disabled");
    }
    let p = req.qget("p");
    let target = match mounts::resolve(&state, &p) {
        Ok(target) => target,
        Err(ResolveErr::Missing) => {
            drain(body, length).await;
            return fail(&req, StatusCode::NOT_FOUND, "error.folder_not_found");
        }
        Err(ResolveErr::Denied) => {
            drain(body, length).await;
            return fail(&req, StatusCode::FORBIDDEN, "error.outside_shared_folder");
        }
    };
    let Some(folder) = target.filter(|p| p.is_dir()) else {
        drain(body, length).await;
        return fail(&req, StatusCode::NOT_FOUND, "error.not_a_folder");
    };
    if !mounts::is_writable(&folder) {
        drain(body, length).await;
        return fail(&req, StatusCode::FORBIDDEN, "error.folder_not_writable");
    }
    let Some(length) = length else {
        return fail(
            &req,
            StatusCode::LENGTH_REQUIRED,
            "error.content_length_required",
        );
    };
    if state.cfg.max_upload > 0 && length > state.cfg.max_upload {
        let size = human(state.cfg.max_upload);
        let response = fail_with(
            &req,
            StatusCode::PAYLOAD_TOO_LARGE,
            "error.max_upload_size",
            &[("size", &size)],
        );
        drain(body, Some(length)).await;
        return response;
    }
    if let Some(free) = free_space(&folder) {
        if length + (1 << 30) > free {
            drain(body, Some(length)).await;
            return fail(
                &req,
                StatusCode::INSUFFICIENT_STORAGE,
                "error.insufficient_disk",
            );
        }
    }

    let name = mounts::safe_upload_name(&req.qget("name"));
    let (dest, file, mut part) = match reserve_upload(&folder, &name) {
        Ok(reserved) => reserved,
        Err(err) => {
            fmt::log(&format!(
                "{} upload {} {}: {err}",
                C::dim(&format!("[{}]", req.ip)),
                name,
                C::bad("failed")
            ));
            drain(body, Some(length)).await;
            return fail(&req, StatusCode::FORBIDDEN, "error.folder_not_writable");
        }
    };

    let written = match write_upload(body, tokio::fs::File::from_std(file), length).await {
        Ok(written) => written,
        Err(err) => {
            fmt::log(&format!(
                "{} upload {} {}: {err}",
                C::dim(&format!("[{}]", req.ip)),
                name,
                C::bad("failed")
            ));
            return fail(&req, StatusCode::BAD_REQUEST, "error.file_not_readable");
        }
    };
    if written != length {
        return fail(&req, StatusCode::BAD_REQUEST, "error.file_not_readable");
    }
    if let Err(err) = std::fs::rename(&part.path, &dest) {
        fmt::log(&format!(
            "{} upload {} {}: {err}",
            C::dim(&format!("[{}]", req.ip)),
            name,
            C::bad("failed")
        ));
        return fail(
            &req,
            StatusCode::INTERNAL_SERVER_ERROR,
            "error.file_not_readable",
        );
    }
    part.done = true;
    let final_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    fmt::log(&format!(
        "{} {} {} {}",
        C::dim(&format!("[{}]", req.ip)),
        C::accent("UPLOAD"),
        final_name,
        human(written)
    ));
    json(
        StatusCode::OK,
        &serde_json::json!({ "ok": true, "name": final_name }),
        &req,
    )
}

/// Throw the request body away. Without this the connection is reset instead of
/// getting the error response, and the sender never learns what went wrong.
///
/// Only a body of a known length can be drained - a chunked body without an end
/// would block forever, so those are answered straight away.
async fn drain(body: Body, length: Option<u64>) {
    let Some(length) = length else {
        return;
    };
    use futures_util::StreamExt;
    let mut stream = body.into_data_stream();
    let mut seen = 0u64;
    while seen < length {
        match stream.next().await {
            Some(Ok(chunk)) => seen += chunk.len() as u64,
            Some(Err(_)) | None => break,
        }
    }
}

/// The temporary file of an upload. It is deleted when the upload doesn't finish - also
/// when the sender hangs up or the server stops halfway.
struct PartFile {
    path: PathBuf,
    done: bool,
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Pick a free name and create its `.part` file. Creating it claims the name, so two
/// people sending `image.jpg` at the same moment never write to the same file.
fn reserve_upload(
    folder: &Path,
    name: &str,
) -> std::io::Result<(PathBuf, std::fs::File, PartFile)> {
    loop {
        let dest = unique_path(folder, name);
        let path = part_path(&dest);
        match std::fs::File::create_new(&path) {
            Ok(file) => return Ok((dest, file, PartFile { path, done: false })),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
}

fn part_path(dest: &Path) -> PathBuf {
    let mut path = dest.as_os_str().to_os_string();
    path.push(".part");
    PathBuf::from(path)
}

/// Write the request body to the upload's temporary file.
async fn write_upload(body: Body, mut file: tokio::fs::File, length: u64) -> std::io::Result<u64> {
    let mut stream = body.into_data_stream();
    let mut written = 0u64;
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| std::io::Error::other(err.to_string()))?;
        file.write_all(&chunk).await?;
        written += chunk.len() as u64;
        if written > length {
            break;
        }
    }
    file.flush().await?;
    Ok(written)
}

/// Don't overwrite an existing file - add " (2)" instead.
fn unique_path(folder: &Path, name: &str) -> PathBuf {
    let taken = |path: &Path| path.exists() || part_path(path).exists();
    let dest = folder.join(name);
    if !taken(&dest) {
        return dest;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let mut i = 2;
    loop {
        let candidate = folder.join(format!("{stem} ({i}){ext}"));
        if !taken(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

/// Free bytes on the volume that holds this path.
#[cfg(unix)]
fn free_space(path: &Path) -> Option<u64> {
    let mut dir = path.to_path_buf();
    while !dir.is_dir() {
        dir = dir.parent()?.to_path_buf();
    }
    let c_path = std::ffi::CString::new(dir.to_string_lossy().as_bytes()).ok()?;
    // SAFETY: the path is a valid NUL-terminated string and `stat` is fully
    // initialised before it is read.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c_path.as_ptr(), &mut stat) != 0 {
            return None;
        }
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    }
}

#[cfg(windows)]
fn free_space(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut dir = path.to_path_buf();
    while !dir.is_dir() {
        dir = dir.parent()?.to_path_buf();
    }
    let wide: Vec<u16> = dir
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut free: u64 = 0;
    // SAFETY: `wide` is NUL-terminated and the output pointer is valid.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        None
    } else {
        Some(free)
    }
}

#[cfg(not(any(unix, windows)))]
fn free_space(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_range_handles_every_form() {
        assert_eq!(
            parse_range(Some("bytes=0-99"), 1000),
            RangeSpec::Bytes(0, 99)
        );
        assert_eq!(
            parse_range(Some("bytes=500-"), 1000),
            RangeSpec::Bytes(500, 999)
        );
        assert_eq!(
            parse_range(Some("bytes=-100"), 1000),
            RangeSpec::Bytes(900, 999)
        );
        assert_eq!(
            parse_range(Some("bytes=0-99999"), 1000),
            RangeSpec::Bytes(0, 999)
        );
        assert_eq!(
            parse_range(Some("bytes=0-99,200-299"), 1000),
            RangeSpec::Full
        );
        assert_eq!(parse_range(Some("bytes=abc"), 1000), RangeSpec::Full);
        assert_eq!(parse_range(Some("bytes=2000-"), 1000), RangeSpec::Unsat);
        assert_eq!(parse_range(None, 1000), RangeSpec::None);
        assert_eq!(parse_range(Some("goat=0-9"), 1000), RangeSpec::None);
    }

    #[test]
    fn safe_next_only_accepts_paths_on_this_server() {
        assert_eq!(safe_next("/dl?p=a b.txt"), "/dl?p=a b.txt");
        for bad in [
            "",
            "x",
            "//evil.example",
            "/\\evil.example",
            "/\nX",
            "/\r\nA: b",
        ] {
            assert_eq!(safe_next(bad), "/", "{bad:?}");
        }
    }

    #[test]
    fn two_uploads_with_one_name_get_their_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let (first, _f1, part1) = reserve_upload(dir.path(), "image.jpg").unwrap();
        let (second, _f2, _part2) = reserve_upload(dir.path(), "image.jpg").unwrap();
        assert_ne!(first, second);
        let path = part1.path.clone();
        assert!(path.exists());
        drop(_f1);
        drop(part1);
        assert!(!path.exists(), "an unfinished upload must be cleaned up");
    }

    #[test]
    fn parse_query_drops_blank_values() {
        let query = parse_query("p=Documents&code=4815&empty=");
        assert_eq!(qget(&query, "p"), "Documents");
        assert_eq!(qget(&query, "code"), "4815");
        assert_eq!(qget(&query, "empty"), "");
        assert!(!query.contains_key("empty"));
    }

    #[test]
    fn parse_query_decodes_and_handles_plus() {
        let query = parse_query("name=my+file%20name.txt");
        assert_eq!(qget(&query, "name"), "my file name.txt");
    }
}
