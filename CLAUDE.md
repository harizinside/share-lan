# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

`share·lan` is a LAN file-sharing server. You point it at files/folders, it serves them over HTTP
to anyone on the same WiFi/LAN via a 4-digit access code or QR scan — no cloud, no accounts, no
client install. README.md is the user-facing doc; treat it as authoritative for behavior/UX
decisions. CLI/console/banner output is English-only; the served web UI additionally supports a
runtime English/Indonesian switcher (see `src/i18n.rs` below).

It is one static Rust binary. Versions up to v0.0.4 were a Python package; that code only exists
in the git history.

## Commands

```bash
cargo build              # build (debug)
cargo build --release    # build (optimised)
cargo test               # run all tests
cargo test --test test_http        # run one file's tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all
cargo run -- ~/some/file.txt        # run the server
```

There is no build step for the web UI: `assets/` is embedded into the binary by `build.rs`.

## Architecture

The app is a Rust crate at the repo root, split into one module per responsibility:

|Module|Responsibility|
|---|---|
|`state.rs`|Top-level constants and the `AppState` (all cross-thread state) plus the `Config` (CLI flags)|
|`i18n.rs`|Loads the embedded `assets/locales/*.json` into a translation table (`t()`, `t_with()`, `get_lang()`)|
|`fmt.rs`|Size formatting (`human()`), ANSI color helper `C`, `log()`/`die()`|
|`qr.rs`|QR matrix/SVG/ASCII rendering|
|`network.rs`|Picks which local IP to advertise (scores interfaces, prefers the default route)|
|`mounts.rs`|Path <-> display-name mapping, path-traversal guard (`resolve`, `ResolveErr`), directory listing/stats|
|`thumb.rs`|Checksums (`crc32_of`, `sha256_of`) + in-memory thumbnail cache|
|`ziputil.rs`|The resumable-ZIP engine (byte-exact plan + emit)|
|`pages.rs`|Serves the HTML/CSS/JS from `assets/` as embedded strings|
|`auth.rs`|4-digit code auth, session cookies, brute-force lockout|
|`console.rs`|The interactive `ls`/`rm`/`qr`/`q` REPL on stdin|
|`banner.rs`|The terminal banner printed on startup / `qr` console command|
|`update.rs`|`sharelan update` — reinstalls from the latest tagged GitHub release (SHA256-checked)|
|`server.rs`|All the axum routes|
|`cli.rs`|clap argument parsing|
|`lib.rs`|The crate root plus `configure()` (fills the state from the CLI flags)|

**One deliberate wrinkle:** `src/lib.rs` exposes the modules so the integration tests in `tests/`
can drive them directly; `src/main.rs` is a thin wrapper that parses the arguments and starts the
server.

- **`AppState`** (`state.rs`) — the single shared state object: active mounts, auth
  sessions/lockouts, CRC/SHA256/thumbnail/ZIP-plan caches, the shared code, the revision counter.
  `AppState::read`/`AppState::write` take a `std::sync::RwLock`; the lock is only ever held for a
  few instructions — never across an `.await`.
- **Mounts** (`mounts.rs`) — the mapping from a dropped filesystem path to the display name the
  recipient sees. Adding/removing paths while the server is live bumps `Inner::revision` so
  connected clients' `/api/rev` poll picks up the change.
- **Path resolution** (`mounts.rs`: `resolve`) — every incoming `p` query param is resolved back
  against the mounts and must not escape them; this is the security boundary for path traversal
  and outward-pointing symlinks. Always route new file-serving code through `resolve()` rather
  than joining paths manually. `realpath()` resolves symlinks and `..` for paths that don't exist
  yet; `normpath()` collapses `.`/`..` lexically.
- **Auth** (`auth.rs`) — 4-digit code auth with per-IP exponential-backoff lockout
  (`Inner::fails`) plus a global failure counter (`Inner::global_fails`) that auto-rotates the
  code after too many attempts LAN-wide.
- **ZIP engine** (`ziputil.rs`) — the resumable-ZIP trick: for folders under `--zip-resume-limit`
  (default 20G), CRCs are precomputed and the exact ZIP byte layout is planned up front so a
  `Range` request into the middle of the ZIP reproduces byte-for-byte what a full download would
  have produced at that offset (this is what `tests/test_zip.rs` verifies). Above the limit it
  falls back to a streaming (non-resumable) ZIP that writes data descriptors.
  **The local file header has no `reserved` field** — the layout is
  `sig | version(2) | flags(2) | method(2) | time(2) | date(2) | crc(4) | csize(4) | usize(4) |
  namelen(2) | extralen(2)`. The central directory *does*
  have a reserved byte (after `extract_version`). Getting this wrong produces ZIPs that most
  readers reject.
- **HTTP layer** (`server.rs`) — an `axum` router with hand-written routing (no framework
  magic). Routes split into page routes (`/`, `/login`), JSON `/api/*` routes (list, rev,
  zipinfo, hash), and byte-serving routes (`/dl`, `/zip`, `/thumb`, `/urls`, `/sums`, `/qr`).
  `/dl` supports `Range`/multi-range for resumable downloads.
- **Frontend** (`pages.rs` + `assets/`) — the entire recipient-facing UI (HTML/CSS/JS) lives in
  `assets/` and is embedded into the binary by `build.rs`. `pages.rs` fills the `__CFG__` and
  `__STRINGS__` placeholders.
- **i18n** (`i18n.rs`) — every recipient-facing string (the JS SPA plus the error/login messages
  `server.rs` sends back) is a translation key resolved against the `sl_lang` cookie (default
  `en`). Translations live in `assets/locales/<code>.json` (flat `{key: string}` files, `en.json`
  the required complete reference, others may be partial and fall back key-by-key to English) —
  dropping in a new file adds a language with no code change, but the binary has to be rebuilt.
- **Networking** (`network.rs`) — picks which local IP to advertise in the QR/banner among
  multiple interfaces (VPN/Docker/Tailscale can all present addresses), scoring candidates and
  preferring the one that matches the default route.
- **Console loop** (`console.rs`) — the interactive `ls`/`rm`/`qr`/`q` REPL that runs on stdin
  while the server thread serves requests, letting users add/remove shared paths without
  restarting. It is skipped on a terminal the process isn't in the foreground of (reading
  from it would suspend the process); pipes are fine. A closed stdin doesn't stop the server.
- **Stopping** (`main.rs`) — `q`/Ctrl-C drop running transfers on purpose. Don't switch to
  axum's graceful shutdown: it waits for every download, and access must be cut off at once.
- **Blocking work** — hashing, folder walks, ZIP planning and thumbnails go through `blocking()`
  in `server.rs`, otherwise they stall every request on that worker thread.

## Test layout

Integration tests spin up a real server on a random port per test (`tests/common/mod.rs:start`)
rather than mocking the HTTP layer — prefer that pattern for new HTTP-facing tests.

- `tests/test_unit.rs` — pure functions: size formatting, `--max-upload` parsing, upload name
  sanitization, `Range` header parsing, duplicate mount naming, add/remove paths while running.
- `tests/test_paths.rs` — path security: `../`, Windows drive paths (`C:`), symlinks pointing
  outside, dotfiles, in-progress `.part` files.
- `tests/test_zip.rs` — exact ZIP byte layout and that a resumed (ranged) fetch matches a
  from-scratch fetch, ZIP64, unicode names, CRC caching.
- `tests/test_http.rs` — end-to-end over real HTTP: auth, QR-scan flow, rate limiting,
  Range/416/multi-range, ZIP resume, streaming-ZIP mode, uploads, size limits, read-only mode,
  `/sums`, `/urls`, `/qr`, `/thumb`.
- `tests/test_console.rs` — the `ls`/`rm`/`qr`/`q` REPL.
- `tests/test_binary.rs` — runs the real program: stopping, upload cleanup, responsiveness.

**Two gotchas when writing HTTP tests:**
- `#[tokio::test]` defaults to a *single-threaded* runtime. The test client is blocking, so the
  server task would never run — use `#[tokio::test(flavor = "multi_thread", worker_threads = 2)]`.
- The test client sends `Connection: close` and reads by `Content-Length`, so a request that the
  server answers without reading the body (an upload error) would reset the connection. The
  server drains the request body before answering an upload error for exactly that reason —
  keep that behaviour if you touch the upload path.

## Distribution

- `.github/workflows/release.yml` — tests on Windows/macOS/Linux, then builds Windows x64, macOS
  Intel + Apple Silicon, Linux x64 + ARM64 (musl) and uploads them to the GitHub release with
  `SHA256SUMS`.
- `install.sh` / `install.ps1` — download the prebuilt binary for the platform, verify its
  SHA-256, put it on `PATH`, and remove an old v0.0.x (Python) installation.
- `sharelan update` — downloads the newest release, checks its SHA-256 and replaces the binary in
  place. A winget install is pointed at `winget upgrade harizinside.ShareLan` instead.
- `packaging/winget/` — the manifest to submit to `microsoft/winget-pkgs` after the first release.
- The release tag must equal `v` + the version in `Cargo.toml` (also for `-rc.N`); CI checks it.
