//! Установка русификаторов: распаковка, бэкап заменяемых файлов, удаление с откатом.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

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

    let sub_norm = if sub.trim().is_empty() {
        String::new()
    } else {
        normalize_rel(sub)?
    };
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
        let target = base.join(&rel);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let full_rel = if sub_norm.is_empty() {
            rel_str
        } else {
            format!("{sub_norm}/{rel_str}")
        };

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("не удалось создать папку {}: {e}", parent.display()))?;
        }
        if target.exists() {
            backup_file(&target, backup_dir, &full_rel)?;
            outcome.backed_up.push(full_rel.clone());
        }
        let mut out = File::create(&target)
            .map_err(|e| format!("не удалось записать файл {}: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("не удалось распаковать {}: {e}", target.display()))?;
        outcome.files.push(full_rel);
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
    fs::copy(src, &target)
        .map_err(|e| format!("не удалось записать файл {}: {e}", target.display()))?;
    Ok(InstallOutcome {
        files: vec![norm],
        backed_up,
    })
}

/// Удалить русификатор: восстановить бэкапы и убрать файлы, добавленные установкой.
pub fn uninstall(record: &InstalledRecord, backup_root: &Path) -> Result<(), String> {
    let game_dir = PathBuf::from(&record.game_dir);
    let backup_dir = backup_root
        .join(crate::paths::safe_segment(&record.game_id))
        .join(crate::paths::safe_segment(&record.loc_id));

    // 1. Убираем файлы, добавленные русификатором (оригиналы восстановим ниже).
    for rel in &record.files {
        if record.backed_up.iter().any(|b| b == rel) {
            continue;
        }
        let p = game_dir.join(rel);
        let _ = fs::remove_file(&p);
        remove_empty_parents(p.parent(), &game_dir);
    }
    // 2. Восстанавливаем оригиналы из бэкапа.
    for rel in &record.backed_up {
        let backup = backup_dir.join(rel);
        let target = game_dir.join(rel);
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
    let mut parts: Vec<&str> = Vec::new();
    for comp in rel.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                return Err(format!(
                    "недопустимый путь «{rel}»: выход за пределы папки игры"
                ))
            }
            other => parts.push(other),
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
    use std::io::Write as _;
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
        let outcome =
            install_zip(&archive, &game, "", &bdir, &mut |m| notes.push(m)).expect("install");
        assert!(outcome.files.is_empty());
        assert!(!tmp.path().join("evil.txt").exists());
        assert_eq!(notes.len(), 1);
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
    }
}
