#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod automation;
mod bins;
mod captions;
mod curator;
mod ingest;
mod models;
mod renderer;
mod server;
mod tracker;
mod transcribe;

use std::net::SocketAddr;
use std::sync::mpsc;
use tauri::{WebviewUrl, WebviewWindowBuilder};

fn parse_cli() -> (bool, String, u16) {
    let args: Vec<String> = std::env::args().collect();
    let mut headless = std::env::var("OPENSSEMBLE_HEADLESS").map(|v| v == "1" || v == "true").unwrap_or(false);
    let mut host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let mut port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8765);

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--headless" => headless = true,
            "--host" if i + 1 < args.len() => {
                host = args[i + 1].clone();
                i += 1;
            }
            "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse() {
                    port = p;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    (headless, host, port)
}

async fn bind_server(host: &str, start_port: u16, allow_fallback: bool) -> (tokio::net::TcpListener, u16) {
    let max_tries = if allow_fallback { 30 } else { 1 };
    for offset in 0..max_tries {
        let p = start_port.saturating_add(offset);
        let addr_str = format!("{host}:{p}");
        if let Ok(addr) = addr_str.parse::<SocketAddr>() {
            if let Ok(listener) = tokio::net::TcpListener::bind(addr).await {
                return (listener, p);
            }
        }
    }
    panic!("Failed to bind OpenSsemble server on {host}:{start_port}");
}

fn main() {
    let (headless, host, port) = parse_cli();

    // Ensure data subdirectories exist immediately
    let _ = models::data_dir();

    if headless {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            std::thread::spawn(|| {
                let _ = ingest::ensure_builtin_assets();
            });
            let (listener, bound_port) = bind_server(&host, port, false).await;
            println!("OpenSsemble (Rust Engine) listening on http://{host}:{bound_port}");
            let app = server::build_router();
            axum::serve(listener, app).await.expect("axum serve failed");
        });
        return;
    }

    // Desktop GUI mode: start embedded axum server on a background thread first
    let (tx, rx) = mpsc::channel::<u16>();
    let host_c = host.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            std::thread::spawn(|| {
                let _ = ingest::ensure_builtin_assets();
            });
            let (listener, bound_port) = bind_server(&host_c, port, true).await;
            let _ = tx.send(bound_port);
            let app = server::build_router();
            let _ = axum::serve(listener, app).await;
        });
    });

    let bound_port = rx.recv().expect("server port");
    let url: tauri::Url = format!("http://{host}:{bound_port}")
        .parse()
        .expect("valid loopback URL");

    tauri::Builder::default()
        .setup(move |app| {
            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
                .title("OpenSsemble")
                .inner_size(1340.0, 860.0)
                .min_inner_size(980.0, 680.0)
                .background_color(tauri::window::Color(7, 9, 19, 255))
                .build()?;
            let _ = win.set_focus();
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error running OpenSsemble desktop app");
}
