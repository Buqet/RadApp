//! Карточка игры: папка установки и список русификаторов.

use crate::app::{RadApp, Toast, View};
use crate::manifest::{ArchiveFormat, CatalogGame, Localization};
use crate::theme;
use crate::ui::human_bytes;
use crate::worker::Job;
use eframe::egui;
use std::path::PathBuf;

pub fn show(app: &mut RadApp, ui: &mut egui::Ui, game_id: &str) {
    let Some(game) = app.manifest.as_ref().and_then(|m| m.game(game_id).cloned()) else {
        // Каталог перезагружается или игры больше нет — возвращаемся в список.
        app.view = View::Catalog;
        return;
    };

    let dir = app.game_dir(&game);
    let have_dir = dir.is_some();

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(2.0);
            if ui
                .button(egui::RichText::new("« Каталог").strong())
                .clicked()
            {
                app.view = View::Catalog;
                return;
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new(&game.title).size(23.0).strong());
            ui.horizontal(|ui| {
                if let Some(p) = &game.publisher {
                    ui.label(egui::RichText::new(p).color(theme::TEXT_DIM));
                }
                if let Some(appid) = game.steam_appid {
                    ui.label(
                        egui::RichText::new(format!("Steam AppID: {appid}"))
                            .small()
                            .color(theme::TEXT_DIM),
                    );
                }
            });
            if let Some(note) = &game.note {
                ui.label(egui::RichText::new(note).color(theme::TEXT_DIM).size(12.5));
            }
            ui.add_space(8.0);

            folder_block(app, ui, &game, dir.as_deref());
            ui.add_space(10.0);

            ui.label(egui::RichText::new("Русификаторы").size(17.0).strong());
            ui.add_space(4.0);
            if game.localizations.is_empty() {
                ui.label(
                    egui::RichText::new("Для этой игры пока нет русификаторов")
                        .color(theme::TEXT_DIM),
                );
            }
            for loc in &game.localizations {
                loc_row(app, ui, &game, loc, have_dir);
                ui.add_space(3.0);
            }
        });
}

/// Блок «Папка игры»: автопоиск Steam, выбор папки, ручной ввод пути.
fn folder_block(
    app: &mut RadApp,
    ui: &mut egui::Ui,
    game: &CatalogGame,
    dir: Option<&std::path::Path>,
) {
    egui::Frame::group(ui.style())
        .fill(theme::CARD)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Папка игры").strong());
            ui.add_space(3.0);
            match dir {
                Some(p) => ui.label(
                    egui::RichText::new(p.display().to_string())
                        .monospace()
                        .color(theme::OK_GREEN),
                ),
                None => ui.label(
                    egui::RichText::new("не найдена — укажите вручную")
                        .monospace()
                        .color(theme::ERR),
                ),
            };
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can_steam = game.steam_appid.is_some();
                if ui
                    .add_enabled(can_steam, egui::Button::new("Найти через Steam"))
                    .on_disabled_hover_text("У игры в каталоге не указан Steam AppID")
                    .clicked()
                {
                    let found = app.recheck_steam(game);
                    app.toast = Some(match found {
                        Some(a) => {
                            let label = if a.name.is_empty() {
                                a.path.display().to_string()
                            } else {
                                format!("«{}» — {}", a.name, a.path.display())
                            };
                            Toast {
                                text: format!("Найдено в Steam (AppID {}): {label}", a.appid),
                                error: false,
                            }
                        }
                        None => Toast {
                            text: "Steam: игра не найдена".into(),
                            error: true,
                        },
                    });
                }
                #[cfg(not(target_os = "linux"))]
                {
                    if ui.button("Выбрать папку…").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title("Выберите папку игры")
                            .pick_folder()
                        {
                            let s = p.display().to_string();
                            app.dir_edit.insert(game.id.clone(), s.clone());
                            app.config.manual_dirs.insert(game.id.clone(), s);
                            app.save_config();
                        }
                    }
                }
            });
            // Ручной ввод пути.
            let current = app
                .config
                .manual_dirs
                .get(&game.id)
                .cloned()
                .or_else(|| dir.map(|d| d.display().to_string()))
                .unwrap_or_default();
            let edit = app.dir_edit.entry(game.id.clone()).or_insert(current);
            let resp = ui.add(
                egui::TextEdit::singleline(edit)
                    .hint_text("Например: D:\\Games\\Slime Rancher")
                    .desired_width(440.0),
            );
            if resp.lost_focus() {
                let value = edit.trim().to_string();
                if value.is_empty() {
                    app.config.manual_dirs.remove(&game.id);
                } else {
                    app.config.manual_dirs.insert(game.id.clone(), value);
                }
                app.save_config();
            }
        });
}

/// Одна строка русификатора с кнопками «Установить», «Скачать архив», «Удалить».
fn loc_row(
    app: &mut RadApp,
    ui: &mut egui::Ui,
    game: &CatalogGame,
    loc: &Localization,
    have_dir: bool,
) {
    // Владеем копиями, чтобы не держать заём app внутри замыканий.
    let installed_version = app
        .installed_for(&game.id)
        .map(|r| (r.loc_id.clone(), r.version.clone()));
    let installed_this = installed_version
        .as_ref()
        .is_some_and(|(id, _)| id == &loc.id);
    let other_version = installed_version
        .as_ref()
        .filter(|(id, _)| id != &loc.id)
        .map(|(_, v)| v.clone());
    let busy = app.task.is_some();

    let width = ui.available_width();
    egui::Frame::group(ui.style())
        .fill(theme::CARD)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width((width - 30.0).max(320.0));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("v{}", loc.version))
                                .strong()
                                .size(15.0)
                                .color(theme::ACCENT),
                        );
                        if let Some(t) = &loc.title {
                            ui.label(egui::RichText::new(t).strong());
                        }
                        if let Some(src) = &loc.source {
                            ui.label(
                                egui::RichText::new(format!("автор: {src}"))
                                    .small()
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        if let Some(date) = &loc.date {
                            ui.label(egui::RichText::new(date).small().color(theme::TEXT_DIM));
                        }
                    });
                    if let Some(desc) = &loc.description {
                        ui.label(egui::RichText::new(desc).color(theme::TEXT_DIM).size(12.5));
                    }
                    ui.horizontal(|ui| {
                        if let Some(v) = &other_version {
                            ui.label(
                                egui::RichText::new(format!("установлена другая версия: v{v}"))
                                    .small()
                                    .color(theme::WARN),
                            );
                        }
                        if let Some(size) = loc.size_bytes {
                            ui.label(
                                egui::RichText::new(human_bytes(size))
                                    .small()
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        let kind = match loc.format {
                            ArchiveFormat::Zip => "zip",
                            ArchiveFormat::Raw => "одиночный файл",
                        };
                        ui.label(egui::RichText::new(kind).small().color(theme::TEXT_DIM));
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Удаление установленного русификатора (с подтверждением).
                    if installed_this {
                        let confirmed = app
                            .confirm_uninstall
                            .as_ref()
                            .is_some_and(|(g, l)| g == &game.id && l == &loc.id);
                        if confirmed {
                            if ui
                                .button(egui::RichText::new("Точно удалить?").color(theme::ERR))
                                .clicked()
                            {
                                if let Some(record) = app.installed_for(&game.id).cloned() {
                                    app.start_task(format!(
                                        "Удаление: {} v{}",
                                        game.title, loc.version
                                    ));
                                    app.send_job(Job::Uninstall { record });
                                }
                                app.confirm_uninstall = None;
                            }
                            if ui.button("Отмена").clicked() {
                                app.confirm_uninstall = None;
                            }
                        } else if ui
                            .add_enabled(!busy, egui::Button::new("Удалить"))
                            .clicked()
                        {
                            app.confirm_uninstall = Some((game.id.clone(), loc.id.clone()));
                        }
                    }
                    // Скачать архив без установки.
                    if ui
                        .add_enabled(!busy, egui::Button::new("Скачать архив"))
                        .on_disabled_hover_text("Дождитесь завершения текущей задачи")
                        .clicked()
                    {
                        let dest = download_dest(game, loc);
                        app.start_task(format!("Скачивание: {} v{}", game.title, loc.version));
                        app.send_job(Job::Download {
                            url: loc.url.clone(),
                            dest,
                            sha256: loc.sha256.clone(),
                        });
                    }
                    // Установка.
                    let label = if installed_this {
                        "Переустановить"
                    } else if installed_version.is_some() {
                        "Установить (заменить текущий)"
                    } else {
                        "Установить"
                    };
                    let install_btn = ui.add_enabled(!busy && have_dir, egui::Button::new(label));
                    let install_btn = if have_dir {
                        install_btn
                    } else {
                        install_btn.on_disabled_hover_text("Сначала укажите папку игры")
                    };
                    if install_btn.clicked() {
                        if let Some(dir) = app.game_dir(game) {
                            let ext = if loc.format == ArchiveFormat::Zip {
                                "zip"
                            } else {
                                "raw"
                            };
                            let cache = app.paths.cache_file(&game.id, &loc.id, ext);
                            app.start_task(format!("{} v{}", game.title, loc.version));
                            app.send_job(Job::Install {
                                game_id: game.id.clone(),
                                game_dir: dir,
                                loc: loc.clone(),
                                cache_file: cache,
                            });
                        }
                    }
                });
            });
        });
}

/// Куда сохранять архив по кнопке «Скачать архив»: ~/Downloads/RadApp/<имя из URL>.
fn download_dest(game: &CatalogGame, loc: &Localization) -> PathBuf {
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("RadApp");
    let name = loc
        .url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty() && !s.contains('?') && !s.contains('%'))
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}-{}.zip", game.id, loc.id));
    dir.join(name)
}
