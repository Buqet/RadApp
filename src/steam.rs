//! Поиск установленных игр Steam: `steamapps/libraryfolders.vdf` + `appmanifest_*.acf`.

use crate::vdf;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct SteamApp {
    pub appid: u32,
    pub name: String,
    /// Папка игры: `<библиотека>/steamapps/common/<installdir>`.
    pub path: PathBuf,
}

/// Стандартные места установки Steam (+ путь из настроек, если указан).
pub fn steam_root_candidates(custom: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(p) = custom {
        roots.push(p.to_path_buf());
    }
    #[cfg(windows)]
    {
        for drive in ["C", "D", "E"] {
            roots.push(PathBuf::from(format!(
                "{drive}:\\Program Files (x86)\\Steam"
            )));
            roots.push(PathBuf::from(format!("{drive}:\\Program Files\\Steam")));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join(".steam/steam"));
            roots.push(home.join(".local/share/Steam"));
            roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("Library/Application Support/Steam"));
        }
    }
    roots
}

/// Все библиотеки Steam, найденные по корням установки (включая дополнительные диски
/// из libraryfolders.vdf).
pub fn steam_libraries(custom_root: Option<&Path>) -> Vec<PathBuf> {
    let mut libs: Vec<PathBuf> = Vec::new();
    for root in steam_root_candidates(custom_root) {
        let steamapps = root.join("steamapps");
        let vdf_path = steamapps.join("libraryfolders.vdf");
        let Ok(text) = std::fs::read_to_string(&vdf_path) else {
            continue;
        };
        let Ok(value) = vdf::parse(&text) else {
            continue;
        };
        if let Some(folders) = value.get("libraryfolders").and_then(vdf::VdfValue::pairs) {
            for (_, entry) in folders {
                if let Some(p) = entry.str_field("path") {
                    let lib = PathBuf::from(p);
                    if lib.join("steamapps").is_dir() && !libs.contains(&lib) {
                        libs.push(lib);
                    }
                }
            }
        }
        // Сам корень тоже считается библиотекой, если папка steamapps существует.
        if steamapps.is_dir() && !libs.contains(&root) {
            libs.push(root);
        }
    }
    libs
}

/// Найти установленную игру по AppID.
pub fn find_app(custom_root: Option<&Path>, appid: u32) -> Option<SteamApp> {
    find_app_in_libraries(&steam_libraries(custom_root), appid)
}

/// То же по готовому списку библиотек (удобно для тестов).
pub fn find_app_in_libraries(libs: &[PathBuf], appid: u32) -> Option<SteamApp> {
    for lib in libs {
        let manifest_path = lib
            .join("steamapps")
            .join(format!("appmanifest_{appid}.acf"));
        let Ok(text) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(value) = vdf::parse(&text) else {
            continue;
        };
        // Обычно манифест завернут в секцию "AppState", но спокойно примем и без неё.
        let state = value.get("AppState").unwrap_or(&value);
        let Some(installdir) = state.str_field("installdir") else {
            continue;
        };
        let name = state.str_field("name").unwrap_or("").to_string();
        let path = lib.join("steamapps").join("common").join(installdir);
        if path.is_dir() {
            return Some(SteamApp { appid, name, path });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_game_in_fake_library() {
        let tmp = tempfile::tempdir().expect("временный каталог");
        let steamapps = tmp.path().join("steamapps");
        let common = steamapps.join("common").join("Slime Rancher");
        fs::create_dir_all(&common).expect("mkdir");
        fs::write(
            steamapps.join("appmanifest_433340.acf"),
            "\"AppState\" { \"appid\" \"433340\" \"name\" \"Slime Rancher\" \"installdir\" \"Slime Rancher\" }",
        )
        .expect("write acf");
        // Путь в vdf не существует — библиотека распознаётся по корню с steamapps.
        fs::write(
            steamapps.join("libraryfolders.vdf"),
            "\"libraryfolders\" { \"0\" { \"path\" \"C:\\\\Nowhere\" \"apps\" { \"433340\" \"100\" } } }",
        )
        .expect("write vdf");

        let libs = steam_libraries(Some(tmp.path()));
        assert_eq!(libs, vec![tmp.path().to_path_buf()]);

        let app = find_app(Some(tmp.path()), 433340).expect("игра найдена");
        assert_eq!(app.name, "Slime Rancher");
        assert_eq!(app.path, common);

        assert!(find_app(Some(tmp.path()), 99999).is_none());
    }

    #[test]
    fn missing_installdir_is_skipped() {
        let tmp = tempfile::tempdir().expect("временный каталог");
        let steamapps = tmp.path().join("steamapps");
        fs::create_dir_all(steamapps.join("common")).expect("mkdir");
        fs::write(
            steamapps.join("appmanifest_42.acf"),
            "\"AppState\" { \"appid\" \"42\" \"name\" \"No Dir\" }",
        )
        .expect("write acf");
        assert!(find_app(Some(tmp.path()), 42).is_none());
    }
}
