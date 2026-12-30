//! share·lan - share files over a LAN. One binary, no server, no accounts.

use std::net::SocketAddr;

use clap::Parser;
use tokio::net::TcpListener;

use sharelan::cli::Args;
use sharelan::fmt::{die, C};
use sharelan::state::Config;
use sharelan::{banner, configure, console, mounts, server, update};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // `sharelan update` is handled before the normal argument parsing, so a folder
    // literally named "update" can still be shared (`sharelan ./update`).
    if argv.len() == 1 && argv[0] == "update" {
        std::process::exit(update::update());
    }
    let args = Args::parse();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => die(&format!("couldn't start the runtime: {err}")),
    };
    let result = runtime.block_on(run(args.config()));
    // Drops the transfers that are still running. Don't wait long: stopping the server
    // means access is cut off now.
    runtime.shutdown_timeout(std::time::Duration::from_millis(500));
    if let Err(message) = result {
        die(&message);
    }
}

/// Try the requested port, hop to the next one if it's taken.
async fn bind_server(host: &str, port: u16) -> Result<(TcpListener, u16), String> {
    let mut last = String::new();
    for candidate in port..port.saturating_add(21) {
        match TcpListener::bind((host, candidate)).await {
            Ok(listener) => return Ok((listener, candidate)),
            Err(err) => {
                let kind = err.kind();
                if kind != std::io::ErrorKind::AddrInUse
                    && kind != std::io::ErrorKind::PermissionDenied
                {
                    return Err(err.to_string());
                }
                last = err.to_string();
            }
        }
    }
    Err(format!(
        "Ports {port}-{} are all in use ({last}). Try a different --port.",
        port.saturating_add(20)
    ))
}

/// Keep the Mac from sleeping while the server runs.
fn keep_awake(no_caffeinate: bool) -> Option<std::process::Child> {
    if cfg!(not(target_os = "macos")) || no_caffeinate {
        return None;
    }
    std::process::Command::new("caffeinate")
        .args(["-i", "-w", &std::process::id().to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
}

async fn run(cfg: Config) -> Result<(), String> {
    let state = configure(cfg)?;
    let (host, port_wanted) = {
        let cfg = &state.cfg;
        (cfg.host.clone(), cfg.port)
    };

    let (listener, port) = bind_server(&host, port_wanted).await?;
    let ip = match &state.cfg.ip {
        Some(ip) => ip.clone(),
        None => state
            .read(|inner| inner.addresses.first().map(|a| a.ip.clone()))
            .unwrap_or_else(|| "127.0.0.1".to_string()),
    };
    state.write(|inner| {
        inner.port = port;
        inner.base_url = format!("http://{ip}:{port}");
    });

    let awake = keep_awake(state.cfg.no_caffeinate);
    banner::print_banner(&state, false);
    if state.cfg.read_only {
        println!("  {}\n", C::dim("Read-only mode: uploads disabled."));
    } else {
        let writable = state.read(|inner| {
            inner
                .mounts
                .iter()
                .any(|(_, path)| path.is_dir() && mounts::is_writable(path))
        });
        if !writable {
            println!(
                "  {}\n",
                C::dim("No writable folder available, so uploads are disabled.")
            );
        }
    }

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    if console::console_available() {
        println!(
            "  {}\n",
            C::dim("Drag a file here + Enter to add it. Type ? for help.")
        );
        let console_state = state.clone();
        std::thread::spawn(move || {
            console::console_loop(console_state, shutdown_tx);
        });
    }

    let app = server::router(state.clone());
    let serve = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    );
    // Deliberately not a graceful shutdown: that would wait for every running download.
    let result = tokio::select! {
        result = async { serve.await } => result,
        // Only an explicit "q" stops the server. When stdin just closes, the sender is
        // dropped, this pattern doesn't match and the server keeps running.
        Ok(()) = shutdown_rx => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    };

    if let Some(mut awake) = awake {
        let _ = awake.kill();
    }
    match result {
        Ok(()) => {
            println!(
                "\n  {} Server stopped. Access is cut off immediately.\n",
                C::ok("✓")
            );
            Ok(())
        }
        Err(err) => Err(format!("the server stopped: {err}")),
    }
}
