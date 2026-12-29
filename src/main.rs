//! Simulator binary: runs the pad UI in a browser with a simulated system.
//! Usage: cargo run --release --bin trackpad-sim   (opens http://localhost:3000)

use std::env;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use trackpad::adapter::SimAdapter;
use trackpad::config::ConfigStore;
use trackpad::engine::Engine;
use trackpad::server::{serve, App};

fn main() {
    let port: u16 = env::var("TRACKPAD_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(3000);
    let config_path = env::var("TRACKPAD_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("config/trackpad.config.json"));

    let store = ConfigStore::open(&config_path, &config_path);
    let config = store.config().clone();
    println!("trackpad simulator");
    println!("  url:         http://localhost:{port}");
    println!("  config file: {}", config_path.display());
    println!("  actions:     simulated (no real volume, brightness or media)");

    let engine = Engine::new(config, Box::new(SimAdapter::new()));
    let app = Arc::new(Mutex::new(App { store, engine, config_rev: 1 }));
    if let Err(e) = serve(app, port) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
