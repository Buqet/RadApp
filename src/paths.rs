//! Пути данных приложения и пользовательская конфигурация.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Адрес каталога русификаторов — файл localizations/manifest.json этого репозитория.
pub const DEFAULT_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/Buqet/RadApp/main/localizations/manifest.json";

#[derive(Debug, Clone)]
pub struct Paths {
    /// Папка данных приложения (конфиг, кэш, бэкапы).
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub installed_file: PathBuf,
    pub config_file: PathBuf,
}

impl Paths {
    pub fn new() -> Self {
        let base = dirs::data_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("RadApp");
        Self {
            data_dir: base.clone(),
            cache_dir: base.join("cache"),
            backup_dir: base.join("backups"),
            installed_file: base.join("installed.json"),
            config_file: base.join("config.json"),
        }
    }

    pub fn ensure_dirs(&self) {
        for dir in [&self.data_dir, &self.cache_dir, &self.backup_dir] {
            let _ = std::fs::create_dir_all(dir);
        }
    }

    /// Папка бэкапов конкретного русификатора.
    pub fn backup_for(&self, game_id: &str, loc_id: &str) -> PathBuf {
        self.backup_dir
            .join(safe_segment(game_id))
            .join(safe_segment(loc_id))
    }

    /// Кэш-файл скачанного русификатора.
    pub fn cache_file(&self, game_id: &str, loc_id: &str, ext: &str) -> PathBuf {
        self.cache_dir.join(format!(
            "{}-{}.{}",
            safe_segment(game_id),
            safe_segment(loc_id),
            ext
        ))
    }
}

impl Default for Paths {
    fn default() -> Self {
        Self::new()
    }
}

/// Безопасный сегмент пути: только буквы-цифры, дефис и подчёркивание.
pub fn safe_segment(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// URL каталога русификаторов.
    #[serde(default = "default_catalog_url")]
    pub catalog_url: String,
    /// Корень установки Steam (необязательно — иначе стандартные пути).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_root: Option<String>,
    /// Папки игр, указанные вручную: game_id → путь.
    #[serde(default)]
    pub manual_dirs: BTreeMap<String, String>,
    /// Оформление интерфейса: dark, midnight или light.
    #[serde(default = "default_ui_theme")]
    pub ui_theme: String,
    /// Акцентный цвет интерфейса: lime, ember, violet, cyan, mint или amber.
    #[serde(default = "default_ui_accent")]
    pub ui_accent: String,
    /// Компактная плотность карточек и отступов.
    #[serde(default)]
    pub compact_ui: bool,
    /// Отключить анимации приложения (системный Reduce Motion Rune действует отдельно).
    #[serde(default)]
    pub reduce_motion: bool,
}

fn default_catalog_url() -> String {
    DEFAULT_CATALOG_URL.to_string()
}

fn default_ui_theme() -> String {
    "dark".to_owned()
}

fn default_ui_accent() -> String {
    "lime".to_owned()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            catalog_url: DEFAULT_CATALOG_URL.to_string(),
            steam_root: None,
            manual_dirs: BTreeMap::new(),
            ui_theme: default_ui_theme(),
            ui_accent: default_ui_accent(),
            compact_ui: false,
            reduce_motion: false,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Config {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("не удалось сериализовать config.json: {e}"))?;
        std::fs::write(&tmp, json)
            .map_err(|e| format!("не удалось записать {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| format!("не удалось сохранить {}: {e}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let tmp = tempfile::tempdir().expect("tmp");
        let path = tmp.path().join("config.json");
        let mut cfg = Config::default();
        assert_eq!(cfg.catalog_url, DEFAULT_CATALOG_URL);
        assert!(cfg.steam_root.is_none());
        assert_eq!(cfg.ui_theme, "dark");
        assert_eq!(cfg.ui_accent, "lime");
        assert!(!cfg.compact_ui);
        assert!(!cfg.reduce_motion);
        cfg.manual_dirs
            .insert("hollow-knight".into(), r"D:\Games\HK".into());
        cfg.ui_theme = "midnight".into();
        cfg.ui_accent = "cyan".into();
        cfg.compact_ui = true;
        cfg.reduce_motion = true;
        cfg.save(&path).expect("save");
        let loaded = Config::load(&path);
        assert_eq!(
            loaded.manual_dirs.get("hollow-knight").unwrap(),
            r"D:\Games\HK"
        );
        assert_eq!(loaded.catalog_url, DEFAULT_CATALOG_URL);
        assert_eq!(loaded.ui_theme, "midnight");
        assert_eq!(loaded.ui_accent, "cyan");
        assert!(loaded.compact_ui);
        assert!(loaded.reduce_motion);
    }

    #[test]
    fn partial_config_falls_back_to_default() {
        let tmp = tempfile::tempdir().expect("tmp");
        let path = tmp.path().join("config.json");
        std::fs::write(&path, r#"{ "manual_dirs": { "g": "/games/g" } }"#).expect("write");
        let cfg = Config::load(&path);
        assert_eq!(cfg.catalog_url, DEFAULT_CATALOG_URL);
        assert_eq!(cfg.manual_dirs.get("g").unwrap(), "/games/g");
        assert_eq!(cfg.ui_theme, "dark");
        assert_eq!(cfg.ui_accent, "lime");
        assert!(!cfg.compact_ui);
        assert!(!cfg.reduce_motion);
    }

    #[test]
    fn safe_segment_replaces_bad_chars() {
        assert_eq!(safe_segment("a b/c"), "a-b-c");
        assert_eq!(safe_segment("hollow-knight"), "hollow-knight");
    }
}
