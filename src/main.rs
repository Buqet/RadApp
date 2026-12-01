//! RadApp — загрузчик русификаторов для игр.
//!
//! Каталог русификаторов живёт в репозитории приложения:
//! https://github.com/Buqet/RadApp (файл `localizations/manifest.json`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod install;
mod local_games;
mod manifest;
mod net;
mod paths;
mod steam;
mod ui;
mod vdf;
mod worker;

use app::RadApp;
use rune::{App, AppSpec};
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("RadApp {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // Режим проверки без GUI: radapp --check [url] — скачать каталог и вывести сводку.
    if let Some(pos) = args.iter().position(|a| a == "--check") {
        let url = args
            .get(pos + 1)
            .filter(|s| !s.starts_with('-'))
            .cloned()
            .unwrap_or_else(|| paths::DEFAULT_CATALOG_URL.to_string());
        exit(run_check(&url));
    }

    let app = App::new(AppSpec {
        setup: Some(RadApp::load_assets),
        ..AppSpec::new(
            "RadApp — загрузчик русификаторов",
            (1040.0, 700.0),
            RadApp::new,
            ui::view,
        )
    });
    let handle = app.handle();
    app.init(move || {
        let mut state = RadApp::new();
        state.start_event_bridge(handle);
        state
    })
    .run();
}

/// Проверка каталога без графического интерфейса.
fn run_check(url: &str) -> i32 {
    println!("RadApp {} — проверка каталога", env!("CARGO_PKG_VERSION"));
    println!("URL: {url}");
    let client = net::http_client();
    match net::fetch_text(&client, url)
        .and_then(|text| manifest::parse_manifest(&text).map_err(|e| e.to_string()))
    {
        Ok(m) => {
            println!(
                "OK: каталог загружен — {} русификаторов для {}",
                m.total_localizations(),
                m.games.len()
            );
            for game in &m.games {
                println!(
                    "  • {} (id: {}, steam_appid: {:?}) — {} русификаторов",
                    game.title,
                    game.id,
                    game.steam_appid,
                    game.localizations.len()
                );
            }
            0
        }
        Err(err) => {
            eprintln!("ОШИБКА: {err}");
            1
        }
    }
}
