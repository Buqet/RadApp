//! Фоновый поток: загрузка каталога, скачивание, установка и удаление русификаторов.

use crate::install::{self, InstalledRecord, InstalledState};
use crate::local_games::LocalLocalization;
use crate::manifest::{self, ArchiveFormat, Localization, Manifest};
use crate::net;
use crate::paths::{Config, Paths};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

/// Задание для фонового потока.
pub enum Job {
    /// Загрузить каталог русификаторов.
    FetchCatalog { url: String },
    /// Скачать обложку игры в отдельном фоновом потоке.
    FetchCover { game_id: String, url: String },
    /// Скачать архив русификатора (без установки).
    Download {
        url: String,
        dest: PathBuf,
        sha256: Option<String>,
    },
    /// Скачать (при необходимости из кэша) и установить русификатор.
    Install {
        game_id: String,
        game_dir: PathBuf,
        loc: Localization,
        cache_file: PathBuf,
    },
    /// Скачать и выполнить уже провалидированный декларативный пакет из `local.rad`.
    InstallLocal(LocalInstall),
    /// Удалить русификатор и восстановить оригинальные файлы.
    Uninstall { record: InstalledRecord },
}

pub struct LocalInstall {
    pub game_id: String,
    pub game_title: String,
    pub game_dir: PathBuf,
    pub loc: LocalLocalization,
    pub cache_file: PathBuf,
}

/// События фонового потока для интерфейса.
pub enum Event {
    /// Каталог загружен и разобран.
    CatalogLoaded(Box<Manifest>),
    /// Обложка игры скачана с ограниченным размером.
    CoverLoaded { game_id: String, bytes: Vec<u8> },
    /// Ошибка загрузки каталога.
    CatalogError(String),
    /// Фаза текущей задачи («Скачивание…», «Распаковка…» и т. п.).
    Phase(String),
    /// Прогресс скачивания.
    Progress { bytes: u64, total: Option<u64> },
    /// Успешное сообщение для строки состояния.
    Info(String),
    /// Ошибка.
    Error(String),
    /// Русификатор установлен.
    Installed(Box<InstalledRecord>),
    /// Русификатор удалён.
    Uninstalled { game_id: String },
    /// Текущая задача завершена (успехом или ошибкой).
    TaskFinished,
}

pub struct WorkerHandle {
    pub jobs: Sender<Job>,
    pub events: Receiver<Event>,
}

pub fn spawn(paths: Paths, _config: Config) -> WorkerHandle {
    let (job_tx, job_rx) = mpsc::channel::<Job>();
    let (event_tx, event_rx) = mpsc::channel::<Event>();
    let _ = std::thread::Builder::new()
        .name("radapp-worker".to_string())
        .spawn(move || {
            let client = net::http_client();
            for job in job_rx {
                let task_finishes = !matches!(&job, Job::FetchCover { .. });
                handle_job(&client, &paths, &event_tx, job);
                if task_finishes {
                    let _ = event_tx.send(Event::TaskFinished);
                }
            }
        });
    WorkerHandle {
        jobs: job_tx,
        events: event_rx,
    }
}

fn handle_job(client: &reqwest::blocking::Client, paths: &Paths, ev: &Sender<Event>, job: Job) {
    match job {
        Job::FetchCatalog { url } => match fetch_manifest(client, &url) {
            Ok(m) => {
                let games = m.games.len();
                let locs = m.total_localizations();
                let _ = ev.send(Event::CatalogLoaded(Box::new(m)));
                let status = if games == 0 {
                    "Каталог пуст".to_owned()
                } else {
                    format!("Каталог загружен: {locs} русификаторов для {games}")
                };
                let _ = ev.send(Event::Info(status));
            }
            Err(e) => {
                let _ = ev.send(Event::CatalogError(format!(
                    "Не удалось загрузить каталог: {e}"
                )));
            }
        },

        Job::FetchCover { game_id, url } => {
            let client = client.clone();
            let events = ev.clone();
            let _ = std::thread::Builder::new()
                .name(format!("radapp-cover-{game_id}"))
                .spawn(move || {
                    if let Ok(bytes) = net::fetch_cover(&client, &url, 4 * 1024 * 1024) {
                        let _ = events.send(Event::CoverLoaded { game_id, bytes });
                    }
                });
        }

        Job::Download { url, dest, sha256 } => {
            let _ = ev.send(Event::Phase("Скачивание архива…".into()));
            if let Err(e) = download_with_progress(client, ev, &url, &dest) {
                let _ = ev.send(Event::Error(format!("Скачивание не удалось: {e}")));
                return;
            }
            if let Some(expected) = sha256 {
                if let Err(e) = verify_sha256(ev, &dest, &expected) {
                    let _ = ev.send(Event::Error(e));
                    return;
                }
            }
            let _ = ev.send(Event::Info(format!("Архив сохранён: {}", dest.display())));
        }

        Job::Install {
            game_id,
            game_dir,
            loc,
            cache_file,
        } => {
            install_localization(client, paths, ev, game_id, game_dir, loc, cache_file);
        }

        Job::InstallLocal(request) => install_embedded_localization(client, paths, ev, request),

        Job::Uninstall { record } => {
            let _ = ev.send(Event::Phase("Удаление русификатора…".into()));
            match install::uninstall(&record, &paths.backup_dir) {
                Ok(()) => {
                    let mut state = InstalledState::load(&paths.installed_file);
                    state.installed.retain(|r| r.game_id != record.game_id);
                    if let Err(e) = state.save(&paths.installed_file) {
                        let _ = ev.send(Event::Error(e));
                        return;
                    }
                    let _ = ev.send(Event::Uninstalled {
                        game_id: record.game_id,
                    });
                    let _ = ev.send(Event::Info(
                        "Русификатор удалён, оригинальные файлы восстановлены".into(),
                    ));
                }
                Err(e) => {
                    let _ = ev.send(Event::Error(format!("Не удалось удалить русификатор: {e}")));
                }
            }
        }
    }
}

fn install_localization(
    client: &reqwest::blocking::Client,
    paths: &Paths,
    ev: &Sender<Event>,
    game_id: String,
    game_dir: PathBuf,
    loc: Localization,
    cache_file: PathBuf,
) {
    // 1. Скачивание, если файла нет в кэше.
    if !cache_file.exists() {
        let _ = ev.send(Event::Phase("Скачивание русификатора…".into()));
        if let Err(e) = download_with_progress(client, ev, &loc.url, &cache_file) {
            let _ = ev.send(Event::Error(format!("Не удалось скачать русификатор: {e}")));
            return;
        }
    }
    // 2. Контрольная сумма (если указана).
    if let Some(expected) = &loc.sha256 {
        if let Err(e) = verify_sha256(ev, &cache_file, expected) {
            let _ = ev.send(Event::Error(e));
            return;
        }
    }
    // 3. Если уже стоит русификатор — откатываем его перед новой установкой.
    let state = InstalledState::load(&paths.installed_file);
    if let Some(old) = state.find(&game_id) {
        let _ = ev.send(Event::Phase("Откат предыдущей установки…".into()));
        let _ = install::uninstall(old, &paths.backup_dir);
    }
    // 4. Бэкап заменяемых файлов и распаковка.
    let backup_dir = paths.backup_for(&game_id, &loc.id);
    let _ = ev.send(Event::Phase("Установка в папку игры…".into()));
    let sub = loc.install_path.clone().unwrap_or_default();
    let outcome = match loc.format {
        ArchiveFormat::Zip => {
            install::install_zip(&cache_file, &game_dir, &sub, &backup_dir, &mut |msg| {
                let _ = ev.send(Event::Info(msg));
            })
        }
        ArchiveFormat::Raw => install::install_raw(&cache_file, &game_dir, &sub, &backup_dir),
    };
    match outcome {
        Ok(outcome) => {
            let record = InstalledRecord {
                game_id: game_id.clone(),
                loc_id: loc.id.clone(),
                version: loc.version.clone(),
                game_dir: game_dir.display().to_string(),
                installed_at: now_unix(),
                files: outcome.files,
                backed_up: outcome.backed_up,
            };
            let mut state = InstalledState::load(&paths.installed_file);
            state.installed.retain(|r| r.game_id != game_id);
            state.installed.push(record.clone());
            if let Err(e) = state.save(&paths.installed_file) {
                let _ = ev.send(Event::Error(e));
                return;
            }
            let _ = ev.send(Event::Installed(Box::new(record)));
            let _ = ev.send(Event::Info(format!(
                "Русификатор v{} установлен в {}",
                loc.version,
                game_dir.display()
            )));
        }
        Err(e) => {
            let _ = ev.send(Event::Error(format!("Установка не удалась: {e}")));
        }
    }
}

fn install_embedded_localization(
    client: &reqwest::blocking::Client,
    paths: &Paths,
    ev: &Sender<Event>,
    request: LocalInstall,
) {
    let LocalInstall {
        game_id,
        game_title,
        game_dir,
        loc,
        cache_file,
    } = request;
    let check = || -> Result<(), String> {
        if !game_dir.is_dir() {
            return Err(format!("папка игры не найдена: {}", game_dir.display()));
        }
        for required in &loc.required_files {
            install::existing_game_file(&game_dir, required)?;
        }
        if let (Some(path), Some(expected)) = (&loc.version_file, &loc.version_contains) {
            let version_file = install::existing_game_file(&game_dir, path)?;
            let metadata = std::fs::metadata(&version_file)
                .map_err(|e| format!("не удалось прочитать {}: {e}", version_file.display()))?;
            const MAX_VERSION_FILE_BYTES: u64 = 1024 * 1024;
            if metadata.len() > MAX_VERSION_FILE_BYTES {
                return Err(format!(
                    "файл версии {} превышает лимит {} байт",
                    version_file.display(),
                    MAX_VERSION_FILE_BYTES
                ));
            }
            let contents = std::fs::read_to_string(&version_file)
                .map_err(|e| format!("не удалось прочитать версию игры: {e}"))?;
            if !contents.contains(expected) {
                return Err(format!(
                    "версия игры не совпадает: файл {} не содержит «{}»",
                    path, expected
                ));
            }
        }
        Ok(())
    };

    if let Err(error) = check() {
        let _ = ev.send(Event::Error(format!("Проверка игры не пройдена: {error}")));
        return;
    }

    let cached_ok = cache_file.exists()
        && std::fs::metadata(&cache_file)
            .is_ok_and(|metadata| metadata.len() <= loc.max_download_bytes)
        && net::sha256_file(&cache_file)
            .is_ok_and(|actual| actual.eq_ignore_ascii_case(&loc.sha256));
    if !cached_ok {
        let _ = std::fs::remove_file(&cache_file);
        let _ = ev.send(Event::Phase("Скачивание по HTTPS…".into()));
        let progress_events = ev.clone();
        if let Err(error) = net::download_to_file_limited(
            client,
            &loc.url,
            &cache_file,
            loc.max_download_bytes,
            move |bytes, total| {
                let _ = progress_events.send(Event::Progress { bytes, total });
            },
        ) {
            let _ = ev.send(Event::Error(format!(
                "Не удалось скачать локализацию: {error}"
            )));
            return;
        }
    }
    if let Err(error) = verify_sha256(ev, &cache_file, &loc.sha256) {
        let _ = ev.send(Event::Error(error));
        return;
    }
    if let Err(error) = check() {
        let _ = ev.send(Event::Error(format!(
            "Проверка игры не пройдена перед установкой: {error}"
        )));
        return;
    }

    let mut state = InstalledState::load(&paths.installed_file);
    if let Some(current) = state.find(&game_id) {
        let _ = ev.send(Event::Error(format!(
            "Уже установлена локализация v{}. Сначала удалите её и восстановите оригинальные файлы.",
            current.version
        )));
        return;
    }

    let backup_dir = paths.backup_for(&game_id, &loc.id);
    let _ = ev.send(Event::Phase("Проверка условий и установка…".into()));
    let install_path = loc.install_path.clone().unwrap_or_default();
    let outcome = match loc.format {
        ArchiveFormat::Zip => install::install_zip(
            &cache_file,
            &game_dir,
            &install_path,
            &backup_dir,
            &mut |message| {
                let _ = ev.send(Event::Info(message));
            },
        ),
        ArchiveFormat::Raw => {
            install::install_raw(&cache_file, &game_dir, &install_path, &backup_dir)
        }
    };
    match outcome {
        Ok(outcome) => {
            let record = InstalledRecord {
                game_id: game_id.clone(),
                loc_id: loc.id.clone(),
                version: loc.version.clone(),
                game_dir: game_dir.display().to_string(),
                installed_at: now_unix(),
                files: outcome.files,
                backed_up: outcome.backed_up,
            };
            state
                .installed
                .retain(|existing| existing.game_id != game_id);
            state.installed.push(record.clone());
            if let Err(error) = state.save(&paths.installed_file) {
                let _ = install::uninstall(&record, &paths.backup_dir);
                let _ = ev.send(Event::Error(format!(
                    "Не удалось сохранить список установок; изменения откатили: {error}"
                )));
                return;
            }
            let _ = ev.send(Event::Installed(Box::new(record)));
            let _ = ev.send(Event::Info(format!(
                "{}: перевод v{} (для игры v{}) установлен",
                game_title, loc.version, loc.game_version
            )));
        }
        Err(error) => {
            let _ = ev.send(Event::Error(format!("Установка не выполнена: {error}")));
        }
    }
}

fn verify_sha256(ev: &Sender<Event>, path: &Path, expected: &str) -> Result<(), String> {
    let _ = ev.send(Event::Phase("Проверка контрольной суммы…".into()));
    match net::sha256_file(path) {
        Ok(actual) if actual.eq_ignore_ascii_case(expected) => Ok(()),
        Ok(actual) => {
            let _ = std::fs::remove_file(path);
            Err(format!(
                "Контрольная сумма не совпала: ожидался {expected}, получен {actual}"
            ))
        }
        Err(e) => Err(format!("Не удалось проверить архив: {e}")),
    }
}

fn download_with_progress(
    client: &reqwest::blocking::Client,
    ev: &Sender<Event>,
    url: &str,
    dest: &Path,
) -> Result<(), String> {
    let ev = ev.clone();
    net::download_to_file(client, url, dest, move |bytes, total| {
        let _ = ev.send(Event::Progress { bytes, total });
    })
    .map(|_| ())
}

fn fetch_manifest(client: &reqwest::blocking::Client, url: &str) -> Result<Manifest, String> {
    let text = net::fetch_text(client, url)?;
    manifest::parse_manifest(&text)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
