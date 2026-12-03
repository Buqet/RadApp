//! Каталог русификаторов — формат `localizations/manifest.json` в репозитории.

use serde::{Deserialize, Serialize};

pub const MANIFEST_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    /// Дата обновления каталога (свободный формат, необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    #[serde(default)]
    pub games: Vec<CatalogGame>,
}

impl Manifest {
    pub fn total_localizations(&self) -> usize {
        self.games.iter().map(|g| g.localizations.len()).sum()
    }

    pub fn game(&self, id: &str) -> Option<&CatalogGame> {
        self.games.iter().find(|g| g.id == id)
    }

    /// Поиск по подстроке: название, id или издатель. Результат отсортирован по названию.
    pub fn search(&self, query: &str) -> Vec<&CatalogGame> {
        let q = query.trim().to_lowercase();
        let mut out: Vec<&CatalogGame> = if q.is_empty() {
            self.games.iter().collect()
        } else {
            self.games
                .iter()
                .filter(|g| {
                    g.title.to_lowercase().contains(&q)
                        || g.id.to_lowercase().contains(&q)
                        || g.publisher
                            .as_deref()
                            .is_some_and(|p| p.to_lowercase().contains(&q))
                })
                .collect()
        };
        out.sort_by_key(|game| game.title.to_lowercase());
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogGame {
    /// Уникальный id игры в каталоге (латиница и дефисы, например "slime-rancher").
    pub id: String,
    /// Отображаемое название игры.
    pub title: String,
    /// Необязательный HTTPS URL обложки для карточки каталога.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// Steam AppID — по нему RadApp ищет папку игры автоматически.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_appid: Option<u32>,
    /// Издатель/студия (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// Заметка: для какой версии игры русификатор и т. п. (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default)]
    pub localizations: Vec<Localization>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Localization {
    /// Id/версия конкретного русификатора (уникальна в рамках игры).
    pub id: String,
    /// Отображаемая версия.
    pub version: String,
    /// Версия игры, с которой совместим этот русификатор (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    /// Дополнение к названию (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// URL архива русификатора (GitHub Releases, файл в репозитории или другой источник).
    pub url: String,
    /// Формат: "zip" (по умолчанию) или "raw" (одиночный файл).
    #[serde(default)]
    pub format: ArchiveFormat,
    /// SHA-256 архива для проверки целостности (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Размер архива в байтах — только для отображения (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Для zip: подпапка внутри папки игры, в которую распаковывается архив ("" — в корень).
    /// Для raw: путь целевого файла относительно папки игры (обязателен).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    /// Автор русификатора (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Описание (необязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Дата релиза русификатора (необязательно, свободный формат).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveFormat {
    #[default]
    Zip,
    Raw,
}

/// Разобрать и проверить каталог.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let manifest: Manifest = serde_json::from_str(text)
        .map_err(|e| format!("не удалось разобрать manifest.json: {e}"))?;
    if manifest.schema != MANIFEST_SCHEMA {
        return Err(format!(
            "версия схемы каталога {} не поддерживается (ожидается {})",
            manifest.schema, MANIFEST_SCHEMA
        ));
    }
    let mut game_ids = std::collections::HashSet::new();
    for game in &manifest.games {
        if !game_ids.insert(game.id.clone()) {
            return Err(format!("в каталоге дублируется id игры «{}»", game.id));
        }
        if let Some(cover) = &game.cover {
            let url = reqwest::Url::parse(cover)
                .map_err(|e| format!("некорректный URL обложки для «{}»: {e}", game.id))?;
            if url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(format!(
                    "обложка для «{}» должна иметь HTTPS URL без учётных данных",
                    game.id
                ));
            }
        }
        let mut loc_ids = std::collections::HashSet::new();
        for loc in &game.localizations {
            if loc.url.trim().is_empty() {
                return Err(format!(
                    "у русификатора «{} v{}» не указан url",
                    game.id, loc.version
                ));
            }
            if loc.format == ArchiveFormat::Raw
                && loc.install_path.as_deref().unwrap_or("").trim().is_empty()
            {
                return Err(format!(
                    "у raw-русификатора «{} v{}» не указан install_path",
                    game.id, loc.version
                ));
            }
            if !loc_ids.insert(loc.id.clone()) {
                return Err(format!(
                    "у игры «{}» дублируется id русификатора «{}»",
                    game.id, loc.id
                ));
            }
        }
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
{
  "schema": 1,
  "updated": "2026-11-30",
  "games": [
    {
      "id": "slime-rancher",
      "title": "Slime Rancher",
      "steam_appid": 433340,
      "note": "Работает с версией 1.4+",
      "localizations": [
        {
          "id": "1.4.4",
          "version": "1.4.4",
          "game_version": "1.4+",
          "title": "ZoG DK",
          "url": "https://github.com/Buqet/RadApp/releases/download/slime-rancher-1.4.4/slime-rancher-rus-1.4.4.zip",
          "format": "zip",
          "sha256": "aa11bb22",
          "size_bytes": 12345678,
          "install_path": "",
          "source": "ZoG DK",
          "description": "Полный перевод игры",
          "date": "2026-11-01"
        },
        {
          "id": "raw-demo",
          "version": "1.0",
          "url": "https://example.com/strings.txt",
          "format": "raw",
          "install_path": "data/strings.txt"
        }
      ]
    }
  ]
}
"#;

    #[test]
    fn parse_full_sample() {
        let m = parse_manifest(SAMPLE).expect("разбор");
        assert_eq!(m.schema, 1);
        assert_eq!(m.updated.as_deref(), Some("2026-11-30"));
        assert_eq!(m.total_localizations(), 2);

        let g = m.game("slime-rancher").expect("игра");
        assert_eq!(g.title, "Slime Rancher");
        assert_eq!(g.steam_appid, Some(433340));
        assert_eq!(g.localizations.len(), 2);

        let zip_loc = &g.localizations[0];
        assert_eq!(zip_loc.format, ArchiveFormat::Zip);
        assert_eq!(zip_loc.version, "1.4.4");
        assert_eq!(zip_loc.game_version.as_deref(), Some("1.4+"));

        let raw_loc = &g.localizations[1];
        assert_eq!(raw_loc.format, ArchiveFormat::Raw);
        assert_eq!(raw_loc.install_path.as_deref(), Some("data/strings.txt"));
    }

    #[test]
    fn cover_url_must_use_https() {
        let valid = SAMPLE.replace(
            "\"title\": \"Slime Rancher\",",
            "\"title\": \"Slime Rancher\",\n      \"cover\": \"https://example.com/cover.jpg\",",
        );
        let manifest = parse_manifest(&valid).expect("HTTPS cover URL is accepted");
        assert_eq!(
            manifest.games[0].cover.as_deref(),
            Some("https://example.com/cover.jpg")
        );

        let invalid = valid.replace(
            "https://example.com/cover.jpg",
            "http://example.com/cover.jpg",
        );
        assert!(parse_manifest(&invalid).is_err());
    }

    #[test]
    fn search_finds_by_title_and_publisher() {
        let m = parse_manifest(SAMPLE).expect("разбор");
        assert_eq!(m.search("slime").len(), 1);
        assert_eq!(m.search("SLIME RANCHER").len(), 1);
        assert_eq!(m.search("нет такой").len(), 0);
        assert_eq!(m.search("").len(), 1);
    }

    #[test]
    fn defaults_are_zip_and_empty_install_path() {
        let m = parse_manifest(
            r#"{ "schema": 1, "games": [ { "id": "g", "title": "G", "localizations": [ { "id": "l", "version": "1", "url": "https://x/y.zip" } ] } ] }"#,
        )
        .expect("разбор");
        let loc = &m.games[0].localizations[0];
        assert_eq!(loc.format, ArchiveFormat::Zip);
        assert_eq!(loc.install_path, None);
        assert_eq!(loc.sha256, None);
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        let m = parse_manifest(
            r#"{ "schema": 1, "unknown": 1, "games": [ { "id": "g", "title": "G", "extra": true, "localizations": [] } ] }"#,
        )
        .expect("разбор");
        assert_eq!(m.games.len(), 1);
    }

    #[test]
    fn schema_mismatch_is_error() {
        assert!(parse_manifest(r#"{ "schema": 99, "games": [] }"#).is_err());
    }

    #[test]
    fn duplicate_game_id_is_error() {
        let text = r#"{ "schema": 1, "games": [
            { "id": "g", "title": "A", "localizations": [] },
            { "id": "g", "title": "B", "localizations": [] }
        ] }"#;
        assert!(parse_manifest(text).is_err());
    }

    #[test]
    fn raw_without_install_path_is_error() {
        let text = r#"{ "schema": 1, "games": [ { "id": "g", "title": "G", "localizations": [
            { "id": "l", "version": "1", "url": "https://x/y.txt", "format": "raw" }
        ] } ] }"#;
        assert!(parse_manifest(text).is_err());
    }
}
