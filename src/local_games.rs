//! Локальные пакеты русификаций, встроенные в исполняемый файл из `Games/`.
//!
//! Этот модуль только читает описания и данные об установке. Команды и скрипты
//! пакетами не поддерживаются и никогда не выполняются.

use crate::install::normalize_rel;
use crate::manifest::ArchiveFormat;
use include_dir::{include_dir, Dir};
use serde::Deserialize;
use std::collections::HashMap;

static EMBEDDED_GAMES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/Games");

/// Максимальный разрешённый размер загружаемого пакета (1 GiB).
pub const MAX_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;

/// Описание игры, встроенное в приложение.
#[derive(Debug, Clone)]
pub struct LocalGame {
    pub id: String,
    pub title: String,
    pub steam_appid: Option<u32>,
    pub localizations: Vec<LocalLocalization>,
    /// Байты `cover.jpg`, встроенные в исполняемый файл.
    pub cover: &'static [u8],
}

/// Установка/версия локализации и её проверенный рецепт загрузки.
#[derive(Debug, Clone)]
pub struct LocalLocalization {
    pub id: String,
    /// Версия самой локализации.
    pub version: String,
    /// Версия игры, под которую выпущена локализация.
    pub game_version: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub source: Option<String>,
    pub url: String,
    pub sha256: String,
    pub format: ArchiveFormat,
    pub install_path: Option<String>,
    pub required_files: Vec<String>,
    pub version_file: Option<String>,
    pub version_contains: Option<String>,
    pub max_download_bytes: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InfoFile {
    schema: u32,
    id: String,
    title: String,
    #[serde(default)]
    steam_appid: Option<u32>,
    cover: String,
    localizations: Vec<InfoLocalization>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InfoLocalization {
    id: String,
    version: String,
    game_version: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeFile {
    schema: u32,
    recipes: Vec<Recipe>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    localization_id: String,
    url: String,
    sha256: String,
    format: ArchiveFormat,
    #[serde(default)]
    install_path: Option<String>,
    #[serde(default)]
    required_files: Vec<String>,
    #[serde(default)]
    version_file: Option<String>,
    #[serde(default)]
    version_contains: Option<String>,
    #[serde(default = "default_max_download_bytes")]
    max_download_bytes: u64,
}

fn default_max_download_bytes() -> u64 {
    MAX_DOWNLOAD_BYTES
}

/// Загрузить локальные игры из прямых дочерних каталогов встроенного `Games/`.
/// Неполные и некорректные каталоги пропускаются, а причины возвращаются в warnings.
pub fn load_embedded() -> (Vec<LocalGame>, Vec<String>) {
    let mut games = Vec::new();
    let mut warnings = Vec::new();
    let mut game_ids = std::collections::HashSet::new();

    for folder in EMBEDDED_GAMES.dirs() {
        let folder_name = folder
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("<unknown>");
        if folder_name.starts_with('_') {
            continue;
        }
        let Some(info) = folder.get_file("info.soml") else {
            warnings.push(format!("Games/{folder_name}: отсутствует info.soml"));
            continue;
        };
        let Some(recipe) = folder.get_file("local.rad") else {
            warnings.push(format!("Games/{folder_name}: отсутствует local.rad"));
            continue;
        };
        let Some(cover) = folder.get_file("cover.jpg") else {
            warnings.push(format!("Games/{folder_name}: отсутствует cover.jpg"));
            continue;
        };
        let (Ok(info_text), Ok(recipe_text)) = (
            std::str::from_utf8(info.contents()),
            std::str::from_utf8(recipe.contents()),
        ) else {
            warnings.push(format!("Games/{folder_name}: TOML-файл не является UTF-8"));
            continue;
        };

        match parse_game_files(info_text, recipe_text, cover.contents()) {
            Ok(game) if game_ids.insert(game.id.clone()) => games.push(game),
            Ok(game) => warnings.push(format!(
                "Games/{folder_name}: дублируется id игры «{}»",
                game.id
            )),
            Err(error) => warnings.push(format!("Games/{folder_name}: {error}")),
        }
    }

    games.sort_by_key(|game| game.title.to_lowercase());
    (games, warnings)
}

fn parse_game_files(
    info_text: &str,
    recipe_text: &str,
    cover: &'static [u8],
) -> Result<LocalGame, String> {
    let info: InfoFile = toml::from_str(info_text)
        .map_err(|error| format!("не удалось разобрать info.soml: {error}"))?;
    let recipe_file: RecipeFile = toml::from_str(recipe_text)
        .map_err(|error| format!("не удалось разобрать local.rad: {error}"))?;

    if info.schema != 1 || recipe_file.schema != 1 {
        return Err("поддерживается только schema = 1 в обоих файлах".into());
    }
    validate_id(&info.id, "id игры")?;
    if info.title.trim().is_empty() {
        return Err("пустое название игры".into());
    }
    if info.cover != "cover.jpg" {
        return Err("поле cover должно точно равняться `cover.jpg`".into());
    }
    if cover.len() < 4 || cover.len() > 20 * 1024 * 1024 || !cover.starts_with(&[0xFF, 0xD8, 0xFF])
    {
        return Err("cover.jpg должен быть JPEG размером от 4 байт до 20 MiB".into());
    }
    if info.localizations.is_empty() {
        return Err("не указано ни одной локализации".into());
    }

    let mut localizations = HashMap::new();
    for localization in info.localizations {
        validate_id(&localization.id, "id локализации")?;
        if localization.version.trim().is_empty() {
            return Err(format!(
                "у локализации «{}» не указана version",
                localization.id
            ));
        }
        if localization.game_version.trim().is_empty() {
            return Err(format!(
                "у локализации «{}» не указана game_version",
                localization.id
            ));
        }
        if localizations
            .insert(localization.id.clone(), localization)
            .is_some()
        {
            return Err("дублируется id локализации в info.soml".into());
        }
    }

    let mut recipes = HashMap::new();
    for recipe in recipe_file.recipes {
        validate_id(&recipe.localization_id, "localization_id рецепта")?;
        if recipes
            .insert(recipe.localization_id.clone(), recipe)
            .is_some()
        {
            return Err("дублируется localization_id в local.rad".into());
        }
    }
    if recipes.is_empty() {
        return Err("в local.rad не указано ни одного рецепта".into());
    }
    for id in recipes.keys() {
        if !localizations.contains_key(id) {
            return Err(format!(
                "рецепт ссылается на неизвестную локализацию «{id}»"
            ));
        }
    }
    for id in localizations.keys() {
        if !recipes.contains_key(id) {
            return Err(format!("для локализации «{id}» отсутствует рецепт"));
        }
    }

    let mut entries = Vec::with_capacity(localizations.len());
    for (id, localization) in localizations {
        let recipe = recipes
            .remove(&id)
            .expect("recipe/localization ids were checked above");
        entries.push(validate_recipe(id, localization, recipe)?);
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(LocalGame {
        id: info.id,
        title: info.title,
        steam_appid: info.steam_appid,
        localizations: entries,
        cover,
    })
}

fn validate_id(id: &str, label: &str) -> Result<(), String> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(format!(
            "{label} «{id}» должен состоять только из ASCII lowercase, цифр и дефисов"
        ));
    }
    Ok(())
}

fn validate_recipe(
    id: String,
    localization: InfoLocalization,
    mut recipe: Recipe,
) -> Result<LocalLocalization, String> {
    let url = reqwest::Url::parse(&recipe.url)
        .map_err(|error| format!("у рецепта «{id}» некорректный URL: {error}"))?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(format!("URL рецепта «{id}» должен использовать HTTPS"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(format!(
            "URL рецепта «{id}» не должен содержать учётные данные"
        ));
    }
    if recipe.sha256.len() != 64 || !recipe.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "у рецепта «{id}» sha256 должен содержать 64 hex-символа"
        ));
    }
    if recipe.max_download_bytes == 0 || recipe.max_download_bytes > MAX_DOWNLOAD_BYTES {
        return Err(format!(
            "у рецепта «{id}» max_download_bytes должен быть от 1 до {MAX_DOWNLOAD_BYTES}"
        ));
    }
    if recipe.version_file.is_some() != recipe.version_contains.is_some() {
        return Err(format!(
            "у рецепта «{id}» version_file и version_contains должны задаваться вместе"
        ));
    }
    if recipe.required_files.is_empty() && recipe.version_file.is_none() {
        return Err(format!(
            "у рецепта «{id}» задайте required_files или пару version_file/version_contains"
        ));
    }

    recipe.install_path = match recipe.install_path {
        Some(path) if path.is_empty() && recipe.format == ArchiveFormat::Zip => Some(String::new()),
        Some(path) => Some(validate_relative_path(&path, "install_path")?),
        None if recipe.format == ArchiveFormat::Raw => {
            return Err(format!("для raw-рецепта «{id}» обязателен install_path"));
        }
        None => None,
    };
    for path in &mut recipe.required_files {
        *path = validate_relative_path(path, "required_files")?;
    }
    if let Some(path) = recipe.version_file.as_mut() {
        *path = validate_relative_path(path, "version_file")?;
    }
    if recipe
        .version_contains
        .as_deref()
        .is_some_and(|needle| needle.is_empty())
    {
        return Err(format!(
            "у рецепта «{id}» version_contains не должен быть пустым"
        ));
    }

    Ok(LocalLocalization {
        id,
        version: localization.version,
        game_version: localization.game_version,
        title: localization.title,
        description: localization.description,
        source: localization.source,
        url: recipe.url,
        sha256: recipe.sha256,
        format: recipe.format,
        install_path: recipe.install_path,
        required_files: recipe.required_files,
        version_file: recipe.version_file,
        version_contains: recipe.version_contains,
        max_download_bytes: recipe.max_download_bytes,
    })
}

fn validate_relative_path(path: &str, label: &str) -> Result<String, String> {
    let trimmed = path.trim();
    let first_component = trimmed.split(['/', '\\']).next().unwrap_or_default();
    // normalize_rel также отсекает `..`; эти проверки закрывают абсолютные/drive
    // пути Windows, которые не распознаются как абсолютные на всех платформах.
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || first_component.contains(':') {
        return Err(format!("{label} должен быть относительным путём: «{path}»"));
    }
    normalize_rel(trimmed).map_err(|error| format!("недопустимый {label}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = r#"
schema = 1
id = "sample-game"
title = "Sample Game"
cover = "cover.jpg"

[[localizations]]
id = "ru"
version = "1.2"
game_version = "3.4"
"#;

    fn recipe(overrides: &str) -> String {
        format!(
            r#"schema = 1
[[recipes]]
localization_id = "ru"
url = "https://example.org/translation.zip"
sha256 = "{}"
format = "zip"
required_files = ["game.exe"]
{}"#,
            "a".repeat(64),
            overrides
        )
    }

    fn parse(recipe_text: &str) -> Result<LocalGame, String> {
        parse_game_files(INFO, recipe_text, &[0xFF, 0xD8, 0xFF, 0xD9])
    }

    #[test]
    fn accepts_valid_minimal_entry() {
        let game = parse_game_files(INFO, &recipe(""), &[0xFF, 0xD8, 0xFF, 0xD9])
            .expect("minimal package should be valid");
        assert_eq!(game.id, "sample-game");
        assert_eq!(game.localizations.len(), 1);
        let localization = &game.localizations[0];
        assert_eq!(localization.version, "1.2");
        assert_eq!(localization.game_version, "3.4");
        assert_eq!(localization.max_download_bytes, MAX_DOWNLOAD_BYTES);
        assert_eq!(game.cover, [0xFF, 0xD8, 0xFF, 0xD9]);
    }

    #[test]
    fn rejects_traversal_in_recipe_paths() {
        let recipe_text = recipe("install_path = \"../outside\"\n");
        assert!(parse(&recipe_text).is_err());
        let recipe_text = recipe("required_files = [\"data/../../outside.dll\"]\n");
        assert!(parse(&recipe_text).is_err());
    }

    #[test]
    fn rejects_non_https_url_and_missing_hash() {
        let text = recipe("").replace("https://", "http://");
        assert!(parse(&text).is_err());

        let text = recipe("").replace(&"a".repeat(64), "");
        assert!(parse(&text).is_err());
    }

    #[test]
    fn rejects_unpaired_version_condition() {
        let recipe_text = recipe("version_file = \"version.txt\"\n");
        assert!(parse(&recipe_text).is_err());
        let recipe_text = recipe("version_contains = \"3.4\"\n");
        assert!(parse(&recipe_text).is_err());
    }

    #[test]
    fn requires_an_explicit_game_precondition() {
        let unguarded = recipe("").replace("required_files = [\"game.exe\"]\n", "");
        assert!(parse(&unguarded).is_err());
    }
}
