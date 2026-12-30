//! The terminal banner printed on startup (and by the `qr` console command).

use crate::fmt::{human, C};
use crate::mounts::dir_stats;
use crate::network::local_hostname;
use crate::qr::qr_ascii;
use crate::server::quote;
use crate::state::AppState;

/// The URL that goes into the QR code.
pub fn share_url(state: &AppState) -> String {
    let (base, code, single_file) = state.read(|inner| {
        (
            inner.base_url.clone(),
            inner.code.clone(),
            inner.single_file.clone(),
        )
    });
    match single_file {
        Some(file) => format!("{base}/dl?p={}&dl=1&code={code}", quote(&file)),
        None => format!("{base}/?code={code}"),
    }
}

pub fn print_banner(state: &AppState, reprint: bool) {
    let (mounts, base_url, code, single_file, addresses, port) = state.read(|inner| {
        (
            inner.mounts.clone(),
            inner.base_url.clone(),
            inner.code.clone(),
            inner.single_file.is_some(),
            inner.addresses.clone(),
            inner.port,
        )
    });
    let no_qr = state.cfg.no_qr;

    println!();
    if !reprint {
        println!(
            "  {} {}  {}",
            C::accent("◆"),
            C::bold("share·lan"),
            C::dim("— running. Ctrl-C to stop.")
        );
        println!();
        if mounts.is_empty() {
            println!(
                "  {} {}",
                C::warn("Nothing shared yet"),
                C::dim("— no files are exposed.")
            );
            println!(
                "  {}",
                C::dim("Drag a file/folder from Finder into this window, then press Enter.")
            );
        } else {
            println!("  {} {} item(s)", C::dim("Shared:"), mounts.len());
        }
        for (name, full) in mounts.iter().take(12) {
            let (count, size, cut) = dir_stats(state, full, std::time::Duration::from_millis(600));
            if full.is_dir() {
                let extra = format!(
                    "{count}{} file, {}{}",
                    if cut { "+" } else { "" },
                    human(size),
                    if cut { "+" } else { "" }
                );
                println!(
                    "    {} {name}/  {}",
                    C::accent("•"),
                    C::dim(&format!("({extra})"))
                );
            } else {
                println!(
                    "    {} {name}  {}",
                    C::accent("•"),
                    C::dim(&format!("({})", human(size)))
                );
            }
        }
        if mounts.len() > 12 {
            println!(
                "    {}",
                C::dim(&format!("… and {} more", mounts.len() - 12))
            );
        }
        println!();
    }
    println!(
        "  {} : {}   {}",
        C::dim("Address"),
        C::bold(&base_url),
        C::dim("← used in the QR code")
    );
    if let Some(alt) = local_hostname(port) {
        println!(
            "  {}    : {alt}  {}",
            C::dim("Also"),
            C::dim("(survives IP changes)")
        );
    }
    println!("  {}    : {}", C::dim("Code"), C::bold(&C::accent(&code)));
    if !no_qr {
        println!();
        if let Some(code) = qr_ascii(&share_url(state)) {
            println!("{code}");
        }
    }
    println!();
    println!(
        "  {} : scan the QR code above{}",
        C::dim("→ On phone"),
        if single_file {
            C::dim(" (downloads the file directly)")
        } else {
            String::new()
        }
    );
    println!(
        "  {}: give them the address + code above",
        C::dim("→ On laptop")
    );
    let others: Vec<String> = addresses
        .iter()
        .skip(1)
        .filter(|a| a.score > -900)
        .take(3)
        .map(|a| {
            if a.iface.is_empty() {
                a.ip.clone()
            } else {
                format!("{} ({})", a.ip, a.iface)
            }
        })
        .collect();
    if !others.is_empty() {
        println!();
        println!(
            "  {} {} {}",
            C::warn("⚠"),
            C::dim("Not loading on the phone? Try another address:"),
            others.join(", ")
        );
    }
    println!();
}
