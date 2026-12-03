//! Состояние RadApp и связь интерфейса Rune с фоновым worker.

use crate::install::{InstalledRecord, InstalledState};
use crate::local_games::LocalGame;
use crate::manifest::{CatalogGame, Manifest};
use crate::paths::{Config, Paths};
use crate::steam;
use crate::worker::{self, Event, Job};
use rune::{AppHandle, Image, ImageCache, ImageLimits, TextEdit, Waker};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Catalog,
    Game(String),
    LocalGame(String),
    Settings,
}

/// Текущая фоновая операция.
pub struct ActiveTask {
    pub label: String,
    pub phase: String,
    pub bytes: u64,
    pub total: Option<u64>,
    pub speed_bps: f64,
    prev_bytes: u64,
    prev_at: Option<Instant>,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
}

pub struct RadApp {
    pub paths: Paths,
    pub config: Config,
    pub manifest: Option<Manifest>,
    pub local_games: Vec<LocalGame>,
    pub local_game_warnings: Vec<String>,
    pub logo_image: Option<Image>,
    pub hero_image: Option<Image>,
    pub cover_images: HashMap<String, Image>,
    pub remote_cover_images: HashMap<String, Image>,
    pending_remote_covers: HashMap<String, Vec<u8>>,
    image_cache: Option<ImageCache>,
    pub catalog_error: Option<String>,
    pub installed: Vec<InstalledRecord>,
    pub search_edit: TextEdit,
    pub catalog_url_edit: TextEdit,
    pub steam_root_edit: TextEdit,
    pub path_edit: TextEdit,
    pub path_edit_game: Option<String>,
    pub view: View,
    pub task: Option<ActiveTask>,
    pub toast: Option<Toast>,
    /// Кэш автопоиска Steam: game_id → найденная папка (или None).
    pub steam_hits: HashMap<String, Option<PathBuf>>,
    /// Пара (game_id, loc_id) с открытым подтверждением удаления.
    pub confirm_uninstall: Option<(String, String)>,
    job_tx: Sender<Job>,
    event_rx: Option<Receiver<Event>>,
}

const REMOTE_COVER_LIMITS: ImageLimits = ImageLimits::new()
    .with_max_side(4096)
    .with_max_pixels(16_777_216)
    .with_max_alloc(64 * 1024 * 1024);

fn load_remote_cover(cache: &ImageCache, bytes: &[u8]) -> Image {
    cache.load_scaled_with_limits(bytes, 180.0, 2.0, REMOTE_COVER_LIMITS)
}

impl RadApp {
    pub fn new() -> Self {
        let paths = Paths::new();
        paths.ensure_dirs();
        let config = Config::load(&paths.config_file);
        let installed = InstalledState::load(&paths.installed_file).installed;
        let (local_games, local_game_warnings) = crate::local_games::load_embedded();
        let worker = worker::spawn(paths.clone(), config.clone());
        let mut app = Self {
            paths,
            catalog_url_edit: TextEdit::new(config.catalog_url.clone()),
            steam_root_edit: TextEdit::new(config.steam_root.clone().unwrap_or_default()),
            config,
            manifest: None,
            local_games,
            local_game_warnings,
            logo_image: None,
            hero_image: None,
            cover_images: HashMap::new(),
            remote_cover_images: HashMap::new(),
            pending_remote_covers: HashMap::new(),
            image_cache: None,
            catalog_error: None,
            installed,
            search_edit: TextEdit::new(""),
            path_edit: TextEdit::new(""),
            path_edit_game: None,
            view: View::Catalog,
            task: None,
            toast: None,
            steam_hits: HashMap::new(),
            confirm_uninstall: None,
            job_tx: worker.jobs,
            event_rx: Some(worker.events),
        };
        app.refresh_catalog();
        app
    }

    /// Декодировать встроенные изображения и сохранить Rune-кэш на весь срок работы UI.
    pub fn load_assets(&mut self, waker: Waker) {
        let cache = ImageCache::new(waker);
        self.logo_image = Some(cache.load_scaled(
            include_bytes!("../assets/radapp-logo.png").as_slice(),
            180.0,
            2.0,
        ));
        self.hero_image = Some(cache.load_scaled(
            include_bytes!("../assets/library-hero.jpg").as_slice(),
            640.0,
            2.0,
        ));
        self.cover_images = self
            .local_games
            .iter()
            .map(|game| (game.id.clone(), cache.load_scaled(game.cover, 180.0, 2.0)))
            .collect();
        for (game_id, bytes) in std::mem::take(&mut self.pending_remote_covers) {
            self.remote_cover_images
                .insert(game_id, load_remote_cover(&cache, bytes.as_slice()));
        }
        self.image_cache = Some(cache);
    }

    /// Передавать события worker в главный поток Rune без периодического polling.
    pub fn start_event_bridge(&mut self, handle: AppHandle<RadApp>) {
        let Some(events) = self.event_rx.take() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("radapp-events".into())
            .spawn(move || {
                while let Ok(event) = events.recv() {
                    handle.update(move |app, _tx| app.apply_event(event));
                }
            });
    }

    /// Загрузить каталог заново (в фоне).
    pub fn refresh_catalog(&mut self) {
        if self.task.is_some() {
            return;
        }
        self.catalog_error = None;
        self.start_task("Загрузка каталога");
        self.send_job(Job::FetchCatalog {
            url: self.config.catalog_url.clone(),
        });
    }

    pub fn start_task(&mut self, label: impl Into<String>) {
        self.task = Some(ActiveTask {
            label: label.into(),
            phase: "Подготовка…".into(),
            bytes: 0,
            total: None,
            speed_bps: 0.0,
            prev_bytes: 0,
            prev_at: None,
        });
    }

    pub fn send_job(&self, job: Job) {
        let _ = self.job_tx.send(job);
    }

    fn apply_event(&mut self, event: Event) {
        match event {
            Event::CatalogLoaded(manifest) => {
                let covers = manifest
                    .games
                    .iter()
                    .filter_map(|game| {
                        game.cover
                            .as_ref()
                            .map(|url| (game.id.clone(), url.clone()))
                    })
                    .take(16)
                    .collect::<Vec<_>>();
                self.manifest = Some(*manifest);
                self.catalog_error = None;
                self.remote_cover_images.clear();
                self.pending_remote_covers.clear();
                for (game_id, url) in covers {
                    self.send_job(Job::FetchCover { game_id, url });
                }
            }
            Event::CoverLoaded { game_id, bytes } => {
                if let Some(cache) = self.image_cache.as_ref() {
                    let image = load_remote_cover(cache, &bytes);
                    self.remote_cover_images.insert(game_id, image);
                } else {
                    self.pending_remote_covers.insert(game_id, bytes);
                }
            }
            Event::CatalogError(text) => {
                self.catalog_error = Some(text.clone());
                self.toast = Some(Toast { text, error: true });
            }
            Event::Phase(phase) => {
                if let Some(task) = &mut self.task {
                    task.phase = phase;
                }
            }
            Event::Progress { bytes, total } => {
                if let Some(task) = &mut self.task {
                    let now = Instant::now();
                    if let Some(prev) = task.prev_at {
                        let dt = now.duration_since(prev).as_secs_f64();
                        if dt > 0.0 && bytes >= task.prev_bytes {
                            let speed = (bytes - task.prev_bytes) as f64 / dt;
                            if speed > 0.0 {
                                task.speed_bps = speed;
                            }
                        }
                    }
                    task.prev_at = Some(now);
                    task.prev_bytes = bytes;
                    task.bytes = bytes;
                    if total.is_some() {
                        task.total = total;
                    }
                }
            }
            Event::Info(text) => self.toast = Some(Toast { text, error: false }),
            Event::Error(text) => self.toast = Some(Toast { text, error: true }),
            Event::Installed(record) => {
                let game_id = record.game_id.clone();
                self.installed.retain(|r| r.game_id != game_id);
                self.installed.push(*record);
            }
            Event::Uninstalled { game_id } => self.installed.retain(|r| r.game_id != game_id),
            Event::TaskFinished => self.task = None,
        }
    }

    pub fn installed_for(&self, game_id: &str) -> Option<&InstalledRecord> {
        self.installed.iter().find(|r| r.game_id == game_id)
    }

    /// Папка игры: сначала указанная вручную, затем кэш автопоиска Steam.
    pub fn game_dir(&mut self, game: &CatalogGame) -> Option<PathBuf> {
        if let Some(dir) = self.config.manual_dirs.get(&game.id) {
            let dir = dir.trim();
            if !dir.is_empty() {
                return Some(PathBuf::from(dir));
            }
        }
        if let Some(hit) = self.steam_hits.get(&game.id) {
            return hit.clone();
        }
        let found = game
            .steam_appid
            .and_then(|appid| {
                let root = self.config.steam_root.as_deref().map(PathBuf::from);
                steam::find_app(root.as_deref(), appid)
            })
            .map(|app| app.path);
        self.steam_hits.insert(game.id.clone(), found.clone());
        found
    }

    /// Папка встроенной игры: вручную заданная либо найденная в Steam.
    pub fn local_game_dir(&mut self, game: &LocalGame) -> Option<PathBuf> {
        if let Some(dir) = self.config.manual_dirs.get(&game.id) {
            let dir = dir.trim();
            if !dir.is_empty() {
                return Some(PathBuf::from(dir));
            }
        }
        if let Some(hit) = self.steam_hits.get(&game.id) {
            return hit.clone();
        }
        let found = game
            .steam_appid
            .and_then(|appid| {
                let root = self.config.steam_root.as_deref().map(PathBuf::from);
                steam::find_app(root.as_deref(), appid)
            })
            .map(|app| app.path);
        self.steam_hits.insert(game.id.clone(), found.clone());
        found
    }

    pub fn open_game(&mut self, game: &CatalogGame) {
        let steam_path = self.game_dir(game).map(|path| path.display().to_string());
        let path = self
            .config
            .manual_dirs
            .get(&game.id)
            .cloned()
            .or(steam_path)
            .unwrap_or_default();
        self.path_edit = TextEdit::new(path);
        self.path_edit_game = Some(game.id.clone());
        self.view = View::Game(game.id.clone());
    }

    pub fn open_local_game(&mut self, game: &LocalGame) {
        let steam_path = self
            .local_game_dir(game)
            .map(|path| path.display().to_string());
        let path = self
            .config
            .manual_dirs
            .get(&game.id)
            .cloned()
            .or(steam_path)
            .unwrap_or_default();
        self.path_edit = TextEdit::new(path);
        self.path_edit_game = Some(game.id.clone());
        self.view = View::LocalGame(game.id.clone());
    }

    pub fn save_game_path(&mut self, game_id: &str) {
        let value = self.path_edit.text.trim().to_owned();
        if value.is_empty() {
            self.config.manual_dirs.remove(game_id);
        } else {
            self.config.manual_dirs.insert(game_id.to_owned(), value);
        }
        self.save_config();
    }

    pub fn recheck_steam(&mut self, game: &CatalogGame) -> Option<steam::SteamApp> {
        self.steam_hits.remove(&game.id);
        let found = game.steam_appid.and_then(|appid| {
            let root = self.config.steam_root.as_deref().map(PathBuf::from);
            steam::find_app(root.as_deref(), appid)
        });
        self.steam_hits
            .insert(game.id.clone(), found.as_ref().map(|a| a.path.clone()));
        found
    }

    pub fn recheck_local_steam(&mut self, game: &LocalGame) -> Option<steam::SteamApp> {
        self.steam_hits.remove(&game.id);
        let found = game.steam_appid.and_then(|appid| {
            let root = self.config.steam_root.as_deref().map(PathBuf::from);
            steam::find_app(root.as_deref(), appid)
        });
        self.steam_hits
            .insert(game.id.clone(), found.as_ref().map(|app| app.path.clone()));
        found
    }

    pub fn sync_settings_edits(&mut self) {
        self.config.catalog_url = self.catalog_url_edit.text.trim().to_owned();
        self.config.steam_root = if self.steam_root_edit.text.trim().is_empty() {
            None
        } else {
            Some(self.steam_root_edit.text.trim().to_owned())
        };
        self.steam_hits.clear();
    }

    pub fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.paths.config_file) {
            self.toast = Some(Toast {
                text: e,
                error: true,
            });
        }
    }
}

impl Default for RadApp {
    fn default() -> Self {
        Self::new()
    }
}
