#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Halyard: an unofficial native desktop client for T3 Code servers, drawn with Rune.

mod app;
mod complete;
mod composer;
mod connect;
mod draft;
mod icons;
mod overlays;
mod panel;
mod rows;
mod scenes;
mod settings;
mod side;
mod sidebar;
mod term;
mod theme;
mod timeline;
#[cfg(test)]
mod ui_tests;
mod view;

use app::App;
use rune::{AppSpec, Chrome, Tx, Waker};

fn setup(s: &mut App, waker: Waker) {
    s.set_waker(waker);
}

fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    s.poll(clock, tx)
}

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("halyard {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let _ = rune_notify::register(&rune_notify::Identity::new("halyard", "Halyard"));
    let spec = AppSpec {
        min_size: Some((720.0, 460.0)),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(view::on_key),
        scenes: scenes::ALL,
        ..AppSpec::new("Halyard", (1240.0, 820.0), App::new, view::view)
    };
    let chrome = Chrome { full_size_content: true, traffic_lights: Some((16.0, 18.0)), drag_regions: true };
    rune::App::new(spec).app_id("halyard").chrome(chrome).on_close(|s, _| s.save()).run();
}
