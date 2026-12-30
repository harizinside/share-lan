//! share·lan - share files over a LAN. One binary, no server, no accounts.
//!
//! The crate is split into one module per responsibility, mirroring the layout the
//! Python version used so both stay easy to compare.

use std::sync::Arc;

pub mod auth;
pub mod banner;
pub mod cli;
pub mod console;
pub mod fmt;
pub mod i18n;
pub mod mounts;
pub mod network;
pub mod pages;
pub mod qr;
pub mod server;
pub mod state;
pub mod thumb;
pub mod update;
pub mod ziputil;

use crate::fmt::C;
use crate::state::{AppState, Config};

/// Fill the shared state from the command line flags.
pub fn configure(cfg: Config) -> Result<Arc<AppState>, String> {
    if !(3..=12).contains(&cfg.code_len) {
        return Err("--code-len must be between 3 and 12.".to_string());
    }
    let code = match &cfg.code {
        Some(code) if code.trim().is_empty() => return Err("--code cannot be empty.".to_string()),
        Some(code) => code.clone(),
        None => auth::new_code(cfg.code_len),
    };
    let (mounts, bad) = mounts::build_mounts(&cfg.paths);
    if !bad.is_empty() {
        let lines: Vec<String> = bad
            .iter()
            .map(|(path, why)| format!("      {}  ({why})", C::bad(path)))
            .collect();
        return Err(format!(
            "There's a problem with these paths, the server isn't starting:\n{}",
            lines.join("\n")
        ));
    }
    let state = Arc::new(AppState::new(cfg));
    state.write(|inner| {
        inner.mounts = mounts;
        inner.code = code;
    });
    mounts::recompute(&state);
    let addresses = network::find_addresses();
    state.write(|inner| inner.addresses = addresses);
    Ok(state)
}
