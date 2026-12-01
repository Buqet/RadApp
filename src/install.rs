//! Установка русификаторов: распаковка, бэкап заменяемых файлов, удаление с откатом.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_ZIP_FILES: usize = 10_000;
const MAX_ZIP_FILE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_ZIP_EXPANDED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Запись об установленном русификаторе (хранится в installed.json).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledRecord {
    pub game_id: String,
    pub loc_id: String,
    pub version: String,
    /// Папка игры, в которую устанавливался русификатор.
    pub game_dir: String,
    /// Unix-время установки.
    pub installed_at: i64,
    /// Относительные пути установленных файлов (от папки игры, через «/»).
    pub files: Vec<String>,
    /// Файлы, у которых были оригиналы (сохранён бэкап).
    pub backed_up: Vec<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct InstalledState {
    pub installed: Vec<InstalledRecord>,
}

impl InstalledState {
    pub fn load(path: &Path) -> InstalledState {
        fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("не удалось сериализовать installed.json: {e}"))?;
        fs::write(&tmp, json).map_err(|e| format!("не удалось записать {}: {e}", tmp.display()))?;
        fs::rename(&tmp, path)
            .map_err(|e| format!("не удалось сохранить {}: {e}", path.display()))?;
        Ok(())
    }

    pub fn find(&self, game_id: &str) -> Option<&InstalledRecord> {
        self.installed.iter().find(|r| r.game_id == game_id)
    }
}

#[derive(Debug)]
pub struct InstallOutcome {
    /// Установленные файлы (относительно папки игры).
    pub files: Vec<String>,
    /// Файлы, заменённые с сохранением бэкапа оригинала.
    pub backed_up: Vec<String>,
}

/// Распаковать zip-архив в `<dest_root>/<sub>`, делая бэкап заменяемых файлов.
pub fn install_zip(
    archive: &Path,
    dest_root: &Path,
    sub: &str,
    backup_dir: &Path,
    note: &mut dyn FnMut(String),
) -> Result<InstallOutcome, String> {
    let file = File::open(archive)
        .map_err(|e| format!("не удалось открыть архив {}: {e}", archive.display()))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("не удалось прочитать zip-архив: {e}"))?;

    if zip.len() > MAX_ZIP_FILES {
        return Err(format!("в архиве больше {MAX_ZIP_FILES} записей"));
    }
    let mut expanded_bytes = 0u64;
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|e| format!("архив повреждён: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        if entry.size() > MAX_ZIP_FILE_BYTES {
            return Err(format!(
                "файл {} в архиве превышает лимит {} байт",
                entry.name(),
                MAX_ZIP_FILE_BYTES
            ));
        }
        expanded_bytes = expanded_bytes
            .checked_add(entry.size())
            .ok_or_else(|| "размер распаковки переполнен".to_owned())?;
        if expanded_bytes > MAX_ZIP_EXPANDED_BYTES {
            return Err(format!(
                "распакованный размер архива превышает лимит {} байт",
                MAX_ZIP_EXPANDED_BYTES
            ));
        }
    }

    let sub_norm = if sub.trim().is_empty() {
        String::new()
    } else {
        normalize_rel(sub)?
    };
    if !sub_norm.is_empty() {
        ensure_no_reparse_components(dest_root, &sub_norm)?;
    }
    let base = if sub_norm.is_empty() {
        dest_root.to_path_buf()
    } else {
        dest_root.join(&sub_norm)
    };
    fs::create_dir_all(&base)
        .map_err(|e| format!("нет доступа к папке {}: {e}", base.display()))?;
    fs::create_dir_all(backup_dir).map_err(|e| {
        format!(
            "не удалось создать папку бэкапов {}: {e}",
            backup_dir.display()
        )
    })?;

    let mut outcome = InstallOutcome {
        files: Vec::new(),
        backed_up: Vec::new(),
    };
    let mut destinations = HashSet::new();
    let result = (|| -> Result<(), String> {
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| format!("архив повреждён: {e}"))?;
            if entry.is_dir() {
                continue;
            }
            // Символьные ссылки из архива не распаковываем.
            if let Some(mode) = entry.unix_mode() {
                if mode & 0o170000 == 0o120000 {
                    note(format!("пропущена ссылка в архиве: {}", entry.name()));
                    continue;
                }
            }
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                note(format!(
                    "пропущен небезопасный путь в архиве: {}",
                    entry.name()
                ));
                continue;
            };
            let rel_str = match normalize_rel(&entry.name().replace('\\', "/")) {
                Ok(path) => path,
                Err(_) => {
                    note(format!(
                        "пропущен небезопасный путь в архиве: {}",
                        entry.name()
                    ));
                    continue;
                }
            };
            if !destinations.insert(rel_str.to_ascii_lowercase()) {
                return Err(format!("в архиве дублируется путь «{rel_str}»"));
            }
            let full_rel = if sub_norm.is_empty() {
                rel_str.clone()
            } else {
                format!("{sub_norm}/{rel_str}")
            };
            ensure_no_reparse_components(dest_root, &full_rel)?;
            let target = base.join(&rel);

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("не удалось создать папку {}: {e}", parent.display()))?;
            }
            if target.exists() {
                backup_file(&target, backup_dir, &full_rel)?;
                outcome.backed_up.push(full_rel.clone());
            }
            outcome.files.push(full_rel.clone());
            let mut out = File::create(&target)
                .map_err(|e| format!("не удалось записать файл {}: {e}", target.display()))?;
            let expected_size = entry.size();
            let mut written = 0u64;
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = entry
                    .read(&mut buffer)
                    .map_err(|e| format!("не удалось распаковать {}: {e}", target.display()))?;
                if read == 0 {
                    break;
                }
                written = written
                    .checked_add(read as u64)
                    .ok_or_else(|| "размер файла при распаковке переполнен".to_owned())?;
                if written > expected_size || written > MAX_ZIP_FILE_BYTES {
                    return Err(format!(
                        "файл {} превысил объявленный или допустимый размер",
                        target.display()
                    ));
                }
                out.write_all(&buffer[..read])
                    .map_err(|e| format!("не удалось записать {}: {e}", target.display()))?;
            }
            if written != expected_size {
                return Err(format!(
                "файл {} распакован не полностью: ожидалось {expected_size}, получено {written} байт",
                target.display()
            ));
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        return match rollback_partial_install(dest_root, backup_dir, &outcome) {
            Ok(()) => Err(error),
            Err(rollback_error) => Err(format!("{error}; {rollback_error}")),
        };
    }
    if outcome.files.is_empty() {
        return Err("в архиве нет пригодных файлов для установки".into());
    }
    Ok(outcome)
}

/// Установить одиночный файл (format = raw) в `<dest_root>/<install_path>`.
pub fn install_raw(
    src: &Path,
    dest_root: &Path,
    install_path: &str,
    backup_dir: &Path,
) -> Result<InstallOutcome, String> {
    let norm = normalize_rel(install_path)?;
    ensure_no_reparse_components(dest_root, &norm)?;
    let target = dest_root.join(&norm);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("не удалось создать папку {}: {e}", parent.display()))?;
    }
    fs::create_dir_all(backup_dir).map_err(|e| {
        format!(
            "не удалось создать папку бэкапов {}: {e}",
            backup_dir.display()
        )
    })?;
    let mut backed_up = Vec::new();
    if target.exists() {
        backup_file(&target, backup_dir, &norm)?;
        backed_up.push(norm.clone());
    }
    if let Err(error) = fs::copy(src, &target) {
        let rollback = if backed_up.iter().any(|path| path == &norm) {
            fs::copy(backup_dir.join(&norm), &target)
                .map(|_| ())
                .map_err(|rollback_error| {
                    format!(
                        "не удалось восстановить оригинал {}: {rollback_error}; резервная копия сохранена в {}",
                        target.display(),
                        backup_dir.join(&norm).display()
                    )
                })
        } else {
            match fs::remove_file(&target) {
                Ok(()) => Ok(()),
                Err(remove_error) if remove_error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(remove_error) => Err(format!(
                    "не удалось удалить частично записанный файл {}: {remove_error}",
                    target.display()
                )),
            }
        };
        return match rollback {
            Ok(()) => Err(format!(
                "не удалось записать файл {}: {error}",
                target.display()
            )),
            Err(rollback_error) => Err(format!(
                "не удалось записать файл {}: {error}; {rollback_error}",
                target.display()
            )),
        };
    }
    Ok(InstallOutcome {
        files: vec![norm],
        backed_up,
    })
}

/// Вернуть канонический путь существующего обычного файла внутри папки игры.
pub fn existing_game_file(game_root: &Path, relative: &str) -> Result<PathBuf, String> {
    let normalized = normalize_rel(relative)?;
    let canonical_root = fs::canonicalize(game_root)
        .map_err(|e| format!("не удалось открыть папку игры {}: {e}", game_root.display()))?;
    if !canonical_root.is_dir() {
        return Err(format!(
            "путь игры не является папкой: {}",
            canonical_root.display()
        ));
    }
    ensure_no_reparse_components(&canonical_root, &normalized)?;
    let target = canonical_root.join(&normalized);
    let metadata = fs::symlink_metadata(&target)
        .map_err(|e| format!("обязательный файл игры не найден {}: {e}", target.display()))?;
    if is_reparse_point(&metadata) || !metadata.is_file() {
        return Err(format!("ожидался обычный файл игры: {}", target.display()));
    }
    let canonical_target = fs::canonicalize(&target)
        .map_err(|e| format!("не удалось проверить файл {}: {e}", target.display()))?;
    if !canonical_target.starts_with(&canonical_root) {
        return Err(format!(
            "файл выходит за пределы игры: {}",
            target.display()
        ));
    }
    Ok(canonical_target)
}

/// Удалить русификатор: восстановить бэкапы и убрать файлы, добавленные установкой.
pub fn uninstall(record: &InstalledRecord, backup_root: &Path) -> Result<(), String> {
    let game_dir = PathBuf::from(&record.game_dir);
    if !game_dir.is_dir() {
        return Err(format!("папка игры не найдена: {}", game_dir.display()));
    }
    let game_dir =
        fs::canonicalize(&game_dir).map_err(|e| format!("не удалось проверить папку игры: {e}"))?;
    let mut normalized_files = Vec::with_capacity(record.files.len());
    let mut unique_files = HashSet::new();
    for rel in &record.files {
        let normalized = normalize_rel(rel)?;
        if !unique_files.insert(normalized.to_ascii_lowercase()) {
            return Err(format!(
                "в записи установки дублируется путь «{normalized}»"
            ));
        }
        ensure_no_reparse_components(&game_dir, &normalized)?;
        let target = game_dir.join(&normalized);
        match fs::symlink_metadata(&target) {
            Ok(metadata) if is_reparse_point(&metadata) || !metadata.is_file() => {
                return Err(format!("ожидался обычный файл игры: {}", target.display()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "не удалось проверить {}: {error}",
                    target.display()
                ));
            }
        }
        normalized_files.push(normalized);
    }

    let mut normalized_backups = Vec::with_capacity(record.backed_up.len());
    let mut unique_backups = HashSet::new();
    for rel in &record.backed_up {
        let normalized = normalize_rel(rel)?;
        let key = normalized.to_ascii_lowercase();
        if !unique_backups.insert(key.clone()) {
            return Err(format!(
                "в записи установки дублируется бэкап «{normalized}»"
            ));
        }
        if !unique_files.contains(&key) {
            return Err(format!(
                "бэкап «{normalized}» не связан с установленным файлом"
            ));
        }
        normalized_backups.push(normalized);
    }

    for rel in record.files.iter().chain(record.backed_up.iter()) {
        let normalized = normalize_rel(rel)?;
        ensure_no_reparse_components(&game_dir, &normalized)?;
    }
    let backup_dir = backup_root
        .join(crate::paths::safe_segment(&record.game_id))
        .join(crate::paths::safe_segment(&record.loc_id));
    if !normalized_backups.is_empty() {
        let canonical_backup_root = fs::canonicalize(backup_root).map_err(|e| {
            format!(
                "не удалось открыть папку резервных копий {}: {e}",
                backup_root.display()
            )
        })?;
        let canonical_backup_dir = fs::canonicalize(&backup_dir).map_err(|e| {
            format!(
                "папка резервной копии не найдена {}: {e}",
                backup_dir.display()
            )
        })?;
        if !canonical_backup_dir.starts_with(&canonical_backup_root) {
            return Err(format!(
                "папка резервной копии выходит за пределы {}",
                backup_root.display()
            ));
        }
        for normalized in &normalized_backups {
            let backup_rel = format!(
                "{}/{}/{}",
                crate::paths::safe_segment(&record.game_id),
                crate::paths::safe_segment(&record.loc_id),
                normalized
            );
            ensure_no_reparse_components(&canonical_backup_root, &backup_rel)?;
            let backup = canonical_backup_root.join(&backup_rel);
            let metadata = fs::symlink_metadata(&backup)
                .map_err(|e| format!("резервная копия не найдена {}: {e}", backup.display()))?;
            if is_reparse_point(&metadata) || !metadata.is_file() {
                return Err(format!(
                    "ожидался обычный файл резервной копии: {}",
                    backup.display()
                ));
            }
            let canonical = fs::canonicalize(&backup)
                .map_err(|e| format!("не удалось проверить бэкап {}: {e}", backup.display()))?;
            if !canonical.starts_with(&canonical_backup_dir) {
                return Err(format!(
                    "бэкап выходит за пределы папки локализации: {}",
                    backup.display()
                ));
            }
        }
    }

    // 1. Убираем файлы, добавленные русификатором (оригиналы восстановим ниже).
    for normalized in &normalized_files {
        if unique_backups.contains(&normalized.to_ascii_lowercase()) {
            continue;
        }
        let p = game_dir.join(normalized);
        match fs::remove_file(&p) {
            Ok(()) => remove_empty_parents(p.parent(), &game_dir),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("не удалось удалить {}: {error}", p.display())),
        }
    }
    // 2. Восстанавливаем оригиналы из бэкапа.
    for normalized in &normalized_backups {
        let backup = backup_dir.join(normalized);
        let target = game_dir.join(normalized);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("не удалось создать папку {}: {e}", parent.display()))?;
        }
        fs::copy(&backup, &target)
            .map_err(|e| format!("не удалось восстановить {}: {e}", target.display()))?;
    }
    // 3. Бэкапы этого русификатора больше не нужны.
    let _ = fs::remove_dir_all(&backup_dir);
    Ok(())
}

fn backup_file(target: &Path, backup_dir: &Path, rel: &str) -> Result<(), String> {
    let backup_path = backup_dir.join(rel);
    if let Some(parent) = backup_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("не удалось создать папку бэкапа {}: {e}", parent.display()))?;
    }
    fs::copy(target, &backup_path)
        .map_err(|e| format!("не удалось создать бэкап {}: {e}", target.display()))?;
    Ok(())
}

/// Проверить, что существующие компоненты пути не содержат ссылок/junctions и
/// что каждый canonical path остаётся внутри canonical root.
fn ensure_no_reparse_components(root: &Path, rel: &str) -> Result<(), String> {
    let normalized = normalize_rel(rel)?;
    let canonical_root = fs::canonicalize(root)
        .map_err(|e| format!("не удалось проверить папку игры {}: {e}", root.display()))?;
    let mut current = canonical_root.clone();
    for part in normalized.split('/') {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if is_reparse_point(&metadata) {
                    return Err(format!(
                        "путь содержит символическую ссылку или reparse point: {}",
                        current.display()
                    ));
                }
                let canonical = fs::canonicalize(&current)
                    .map_err(|e| format!("не удалось проверить путь {}: {e}", current.display()))?;
                if !canonical.starts_with(&canonical_root) {
                    return Err(format!(
                        "путь выходит за пределы папки игры: {}",
                        current.display()
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => {
                return Err(format!(
                    "не удалось проверить путь {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn rollback_partial_install(
    dest_root: &Path,
    backup_dir: &Path,
    outcome: &InstallOutcome,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for rel in outcome.files.iter().rev() {
        let Ok(normalized) = normalize_rel(rel) else {
            errors.push(format!("не удалось проверить путь отката «{rel}»"));
            continue;
        };
        if let Err(error) = ensure_no_reparse_components(dest_root, &normalized) {
            errors.push(error);
            continue;
        }
        let target = dest_root.join(&normalized);
        if outcome.backed_up.iter().any(|backup| backup == rel) {
            let backup = backup_dir.join(&normalized);
            if let Some(parent) = target.parent() {
                if let Err(error) = fs::create_dir_all(parent) {
                    errors.push(format!(
                        "не удалось создать {} при откате: {error}",
                        parent.display()
                    ));
                    continue;
                }
            }
            if let Err(error) = fs::copy(&backup, &target) {
                errors.push(format!(
                    "не удалось восстановить {}: {error}",
                    target.display()
                ));
            }
        } else {
            match fs::remove_file(&target) {
                Ok(()) => remove_empty_parents(target.parent(), dest_root),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    errors.push(format!("не удалось удалить {}: {error}", target.display()))
                }
            }
        }
    }
    if errors.is_empty() {
        // Не удаляем резервные копии, пока не подтверждён полный откат.
        let _ = fs::remove_dir_all(backup_dir);
        Ok(())
    } else {
        Err(format!(
            "откат выполнен не полностью; резервные копии сохранены в {}: {}",
            backup_dir.display(),
            errors.join("; ")
        ))
    }
}

/// Убирать пустые папки после удаления файлов, не трогая саму папку игры.
fn remove_empty_parents(mut dir: Option<&Path>, stop: &Path) {
    while let Some(d) = dir {
        if d == stop {
            break;
        }
        match fs::read_dir(d) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    break; // папка не пустая — выходим из рекурсии
                }
            }
            Err(_) => break,
        }
        if fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

/// Нормализовать относительный путь: «/» как разделитель, без «..», «.» и пустых частей.
pub fn normalize_rel(rel: &str) -> Result<String, String> {
    let rel = rel.trim().replace('\\', "/");
    if rel.is_empty() {
        return Err("пустой относительный путь".into());
    }
    if rel.starts_with('/') || rel.contains('\0') {
        return Err(format!("недопустимый абсолютный путь «{rel}»"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for comp in rel.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                return Err(format!(
                    "недопустимый путь «{rel}»: выход за пределы папки игры"
                ))
            }
            other => {
                if other.contains(':')
                    || other.ends_with([' ', '.'])
                    || other
                        .chars()
                        .any(|c| c.is_control() || "<>\"|?*".contains(c))
                {
                    return Err(format!("недопустимый компонент пути «{other}»"));
                }
                let device = other
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                    || (device.len() == 4
                        && (device.starts_with("COM") || device.starts_with("LPT"))
                        && device.as_bytes()[3].is_ascii_digit()
                        && device.as_bytes()[3] != b'0')
                {
                    return Err(format!("зарезервированное имя Windows в пути «{other}»"));
                }
                parts.push(other)
            }
        }
    }
    if parts.is_empty() {
        return Err(format!("пустой относительный путь «{rel}»"));
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn make_zip(path: &Path, entries: &[(&str, &str)]) {
        let file = File::create(path).expect("создать zip");
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, content) in entries {
            zip.start_file(*name, options).expect("start_file");
            zip.write_all(content.as_bytes()).expect("write");
        }
        zip.finish().expect("finish");
    }

    #[test]
    fn install_zip_backups_and_uninstall_restores() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let broot = tmp.path().join("backups");
        let bdir = broot.join("g").join("l");
        fs::create_dir_all(game.join("data")).expect("mkdir");
        fs::write(game.join("a.txt"), "ОРГИНАЛ").expect("write");

        let archive = tmp.path().join("rus.zip");
        make_zip(&archive, &[("a.txt", "РУС"), ("data/b.txt", "НОВЫЙ")]);

        let outcome = install_zip(&archive, &game, "", &bdir, &mut |_| {}).expect("install");
        assert_eq!(outcome.backed_up, vec!["a.txt"]);
        assert_eq!(outcome.files.len(), 2);
        assert_eq!(fs::read_to_string(game.join("a.txt")).unwrap(), "РУС");
        assert_eq!(
            fs::read_to_string(game.join("data/b.txt")).unwrap(),
            "НОВЫЙ"
        );
        assert_eq!(fs::read_to_string(bdir.join("a.txt")).unwrap(), "ОРГИНАЛ");

        let record = InstalledRecord {
            game_id: "g".into(),
            loc_id: "l".into(),
            version: "1".into(),
            game_dir: game.display().to_string(),
            installed_at: 0,
            files: outcome.files.clone(),
            backed_up: outcome.backed_up.clone(),
        };
        uninstall(&record, &broot).expect("uninstall");
        assert_eq!(fs::read_to_string(game.join("a.txt")).unwrap(), "ОРГИНАЛ");
        assert!(!game.join("data/b.txt").exists());
        assert!(!game.join("data").exists());
    }

    #[test]
    fn install_zip_into_subfolder() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let bdir = tmp.path().join("bk").join("g").join("l");
        fs::create_dir_all(game.join("Data")).expect("mkdir");
        fs::write(game.join("Data").join("strings.txt"), "ORIG").expect("write");

        let archive = tmp.path().join("rus.zip");
        make_zip(&archive, &[("strings.txt", "RUS")]);

        let outcome = install_zip(&archive, &game, "Data", &bdir, &mut |_| {}).expect("install");
        assert_eq!(outcome.files, vec!["Data/strings.txt"]);
        assert_eq!(outcome.backed_up, vec!["Data/strings.txt"]);
        assert_eq!(
            fs::read_to_string(game.join("Data").join("strings.txt")).unwrap(),
            "RUS"
        );
        assert_eq!(
            fs::read_to_string(bdir.join("Data").join("strings.txt")).unwrap(),
            "ORIG"
        );
    }

    #[test]
    fn install_zip_skips_traversal_entries() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let bdir = tmp.path().join("bk");
        fs::create_dir_all(&game).expect("mkdir");

        let archive = tmp.path().join("evil.zip");
        make_zip(&archive, &[("../evil.txt", "BAD")]);

        let mut notes = Vec::new();
        let result = install_zip(&archive, &game, "", &bdir, &mut |m| notes.push(m));
        assert!(result.is_err());
        assert!(!tmp.path().join("evil.txt").exists());
        assert_eq!(notes.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_later_zip_entry_rolls_back_previous_writes() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let backup = tmp.path().join("backup");
        fs::create_dir_all(&game).expect("mkdir");
        fs::write(game.join("a.txt"), "ORIGINAL").expect("write original");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&outside).expect("outside dir");
        std::os::unix::fs::symlink(&outside, game.join("link")).expect("symlink");
        let archive = tmp.path().join("unsafe.zip");
        make_zip(&archive, &[("a.txt", "NEW"), ("link/evil.txt", "BAD")]);

        let result = install_zip(&archive, &game, "", &backup, &mut |_| {});
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(game.join("a.txt")).unwrap(), "ORIGINAL");
        assert!(!outside.join("evil.txt").exists());
        assert!(!backup.exists());
    }

    #[cfg(unix)]
    #[test]
    fn incomplete_zip_rollback_keeps_original_backup() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let backup = tmp.path().join("backup");
        fs::create_dir_all(&game).expect("mkdir");
        let outside = tmp.path().join("outside.txt");
        fs::write(&outside, "OUTSIDE").expect("outside file");
        fs::write(game.join("a.txt"), "ORIGINAL").expect("original");
        let archive = tmp.path().join("unsafe.zip");
        make_zip(
            &archive,
            &[
                ("a.txt", "NEW"),
                ("../trigger.txt", "BAD"),
                ("a.txt/child.txt", "BAD"),
            ],
        );

        let game_for_note = game.clone();
        let result = install_zip(&archive, &game, "", &backup, &mut |message| {
            if message.contains("небезопасный путь") {
                fs::remove_file(game_for_note.join("a.txt")).expect("remove installed file");
                std::os::unix::fs::symlink(&outside, game_for_note.join("a.txt"))
                    .expect("swap file for symlink");
            }
        });

        let error = result.expect_err("rollback should report the unexpected symlink");
        assert!(error.contains("резервные копии сохранены"));
        assert_eq!(
            fs::read_to_string(backup.join("a.txt")).unwrap(),
            "ORIGINAL"
        );
        assert_eq!(fs::read_to_string(&outside).unwrap(), "OUTSIDE");
    }

    #[test]
    fn uninstall_missing_backup_does_not_delete_new_files() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let backup_root = tmp.path().join("backups");
        let backup_dir = backup_root.join("g").join("l");
        fs::create_dir_all(&game).expect("game dir");
        fs::create_dir_all(&backup_dir).expect("backup dir");
        fs::write(game.join("added.txt"), "TRANSLATION").expect("installed file");

        let record = InstalledRecord {
            game_id: "g".into(),
            loc_id: "l".into(),
            version: "1".into(),
            game_dir: game.display().to_string(),
            installed_at: 0,
            files: vec!["added.txt".into(), "replaced.txt".into()],
            backed_up: vec!["replaced.txt".into()],
        };
        assert!(uninstall(&record, &backup_root).is_err());
        assert_eq!(
            fs::read_to_string(game.join("added.txt")).unwrap(),
            "TRANSLATION"
        );
    }

    #[test]
    fn install_raw_writes_and_backups() {
        let tmp = tempdir().expect("tmp");
        let game = tmp.path().join("game");
        let broot = tmp.path().join("bk");
        let bdir = broot.join("g").join("l");
        fs::create_dir_all(&game).expect("mkdir");
        fs::write(game.join("strings.txt"), "ORIG").expect("write");

        let src = tmp.path().join("downloaded.txt");
        fs::write(&src, "RUS").expect("write");

        let outcome = install_raw(&src, &game, "strings.txt", &bdir).expect("install");
        assert_eq!(outcome.files, vec!["strings.txt"]);
        assert_eq!(outcome.backed_up, vec!["strings.txt"]);
        assert_eq!(fs::read_to_string(game.join("strings.txt")).unwrap(), "RUS");

        let record = InstalledRecord {
            game_id: "g".into(),
            loc_id: "l".into(),
            version: "1".into(),
            game_dir: game.display().to_string(),
            installed_at: 0,
            files: outcome.files,
            backed_up: outcome.backed_up,
        };
        uninstall(&record, &broot).expect("uninstall");
        assert_eq!(
            fs::read_to_string(game.join("strings.txt")).unwrap(),
            "ORIG"
        );
    }

    #[test]
    fn installed_state_roundtrip() {
        let tmp = tempdir().expect("tmp");
        let path = tmp.path().join("installed.json");
        let mut state = InstalledState::default();
        state.installed.push(InstalledRecord {
            game_id: "g".into(),
            loc_id: "l".into(),
            version: "1.0".into(),
            game_dir: "/games/g".into(),
            installed_at: 42,
            files: vec!["a.txt".into()],
            backed_up: vec![],
        });
        state.save(&path).expect("save");
        let loaded = InstalledState::load(&path);
        assert_eq!(loaded.installed.len(), 1);
        assert_eq!(loaded.find("g").unwrap().version, "1.0");
        assert!(loaded.find("x").is_none());
    }

    #[test]
    fn normalize_rel_rules() {
        assert_eq!(normalize_rel("a/./b/").unwrap(), "a/b");
        assert_eq!(
            normalize_rel("Data\\ui\\text.txt").unwrap(),
            "Data/ui/text.txt"
        );
        assert!(normalize_rel("../x").is_err());
        assert!(normalize_rel("").is_err());
        assert!(normalize_rel("//").is_err());
        assert!(normalize_rel(r"C:\Windows\system.ini").is_err());
        assert!(normalize_rel(r"\\server\share\file.txt").is_err());
        assert!(normalize_rel("file.txt:stream").is_err());
        assert!(normalize_rel("CON").is_err());
        assert!(normalize_rel("trailing.").is_err());
    }
}
