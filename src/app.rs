//! Состояние приложения и главный цикл egui.

use crate::install::{InstalledRecord, InstalledState};
use crate::manifest::{CatalogGame, Manifest};
use crate::paths::{Config, Paths};
use crate::steam;
use crate::worker::{self, Event, Job};
use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Catalog,
    Game(String),
    Settings,
}

/// Выполняющаяся фоновая задача.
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
    pub catalog_error: Option<String>,
    pub installed: Vec<InstalledRecord>,
    pub search: String,
    pub view: View,
    pub task: Option<ActiveTask>,
    pub toast: Option<Toast>,
    /// Кэш автопоиска Steam: game_id → найденная папка (или None).
    pub steam_hits: HashMap<String, Option<PathBuf>>,
    /// Тексты ручного ввода папок в карточках игр.
    pub dir_edit: HashMap<String, String>,
    /// Пара (game_id, loc_id) с открытым подтверждением удаления.
    pub confirm_uninstall: Option<(String, String)>,
    job_tx: Sender<Job>,
    event_rx: std::sync::mpsc::Receiver<Event>,
}

impl RadApp {
    pub fn new() -> Self {
        let paths = Paths::new();
        paths.ensure_dirs();
        let config = Config::load(&paths.config_file);
        let installed = InstalledState::load(&paths.installed_file).installed;
        let handle = worker::spawn(paths.clone(), config.clone());
        let mut app = Self {
            paths,
            config,
            manifest: None,
            catalog_error: None,
            installed,
            search: String::new(),
            view: View::Catalog,
            task: None,
            toast: None,
            steam_hits: HashMap::new(),
            dir_edit: HashMap::new(),
            confirm_uninstall: None,
            job_tx: handle.jobs,
            event_rx: handle.events,
        };
        app.refresh_catalog();
        app
    }

    /// Загрузить каталог заново (фоновая задача).
    pub fn refresh_catalog(&mut self) {
        if self.task.is_some() {
            return;
        }
        self.catalog_error = None;
        self.task = Some(ActiveTask {
            label: "Загрузка каталога".into(),
            phase: "Подключение…".into(),
            bytes: 0,
            total: None,
            speed_bps: 0.0,
            prev_bytes: 0,
            prev_at: None,
        });
        let _ = self.job_tx.send(Job::FetchCatalog {
            url: self.config.catalog_url.clone(),
        });
    }

    /// Поставить задачу в работу (вызывается перед send_job).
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

    fn poll_events(&mut self) {
        while let Ok(event) = self.event_rx.try_recv() {
            match event {
                Event::CatalogLoaded(m) => {
                    self.manifest = Some(*m);
                    self.catalog_error = None;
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
                Event::Info(text) => {
                    self.toast = Some(Toast { text, error: false });
                }
                Event::Error(text) => {
                    self.toast = Some(Toast { text, error: true });
                }
                Event::Installed(record) => {
                    let game_id = record.game_id.clone();
                    self.installed.retain(|r| r.game_id != game_id);
                    self.installed.push(*record);
                }
                Event::Uninstalled { game_id, .. } => {
                    self.installed.retain(|r| r.game_id != game_id);
                }
                Event::TaskFinished => {
                    self.task = None;
                }
            }
        }
    }

    pub fn installed_for(&self, game_id: &str) -> Option<&InstalledRecord> {
        self.installed.iter().find(|r| r.game_id == game_id)
    }

    /// Папка игры: сначала указанная вручную, затем автопоиск через Steam.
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

    /// Повторный поиск папки игры через Steam.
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

impl eframe::App for RadApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        if self.task.is_some() {
            // Плавный прогресс, пока работает фоновая задача.
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        crate::ui::show(self, ctx);
    }
}
