//! Список игр каталога.

use crate::app::{RadApp, View};
use crate::manifest::CatalogGame;
use crate::theme;
use crate::ui::plural_ru;
use eframe::egui;

pub fn show(app: &mut RadApp, ui: &mut egui::Ui) {
    // Ошибка первого входа: каталога нет совсем.
    if app.manifest.is_none() {
        if let Some(err) = app.catalog_error.clone() {
            error_state(app, ui, &err);
            return;
        }
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.add(egui::Spinner::new());
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Загрузка каталога…").color(theme::TEXT_DIM));
        });
        return;
    }

    let Some(manifest) = app.manifest.clone() else {
        return;
    };

    if manifest.games.is_empty() {
        empty_catalog(ui);
        return;
    }

    let games = manifest.search(&app.search);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if games.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("По запросу ничего не найдено").color(theme::TEXT_DIM),
                );
            }
            for game in &games {
                card(app, ui, game);
                ui.add_space(3.0);
            }
        });
}

fn error_state(app: &mut RadApp, ui: &mut egui::Ui, err: &str) {
    ui.add_space(30.0);
    egui::Frame::group(ui.style())
        .fill(theme::CARD)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("Не удалось загрузить каталог")
                    .size(17.0)
                    .strong()
                    .color(theme::ERR),
            );
            ui.add_space(4.0);
            ui.label(egui::RichText::new(err).color(theme::TEXT_DIM));
            ui.add_space(8.0);
            if ui.button("Повторить").clicked() {
                app.refresh_catalog();
            }
        });
}

fn empty_catalog(ui: &mut egui::Ui) {
    ui.add_space(30.0);
    egui::Frame::group(ui.style())
        .fill(theme::CARD)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Каталог пуст").size(17.0).strong());
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "Добавьте русификаторы в localizations/manifest.json этого репозитория — \
                     приложение подтянет их после нажатия «Обновить каталог».\n\
                     Формат каталога описан в README.",
                )
                .color(theme::TEXT_DIM),
            );
            ui.add_space(6.0);
            ui.hyperlink_to(
                "Открыть репозиторий RadApp",
                "https://github.com/Buqet/RadApp",
            );
        });
}

fn card(app: &mut RadApp, ui: &mut egui::Ui, game: &CatalogGame) {
    // Данные о установленной версии — владеем копией, чтобы не держать заём app.
    let installed_version = app.installed_for(&game.id).map(|r| r.version.clone());

    let width = ui.available_width();
    let response = egui::Frame::group(ui.style())
        .fill(theme::CARD)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width((width - 30.0).max(220.0));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&game.title).size(16.0).strong());
                        if let Some(p) = &game.publisher {
                            ui.label(egui::RichText::new(p).small().color(theme::TEXT_DIM));
                        }
                    });
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        if let Some(version) = &installed_version {
                            ui.label(
                                egui::RichText::new(format!("установлен v{version}"))
                                    .small()
                                    .color(theme::OK_GREEN),
                            );
                        }
                        if let Some(appid) = game.steam_appid {
                            ui.label(
                                egui::RichText::new(format!("Steam {appid}"))
                                    .small()
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        let n = game.localizations.len();
                        if n > 0 {
                            ui.label(
                                egui::RichText::new(plural_ru(
                                    n,
                                    "русификатор",
                                    "русификатора",
                                    "русификаторов",
                                ))
                                .small()
                                .color(theme::TEXT_DIM),
                            );
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Открыть »").clicked() {
                        app.view = View::Game(game.id.clone());
                    }
                });
            });
        })
        .response;
    if response.clicked() {
        app.view = View::Game(game.id.clone());
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}
