//! Интерфейс: маршрутизация и общие панели.

pub mod catalog;
pub mod game;
pub mod settings;

use crate::app::{RadApp, View};
use crate::theme;
use eframe::egui;

pub fn show(app: &mut RadApp, ctx: &egui::Context) {
    top_bar(app, ctx);
    bottom_bar(app, ctx);
    egui::CentralPanel::default().show(ctx, |ui| {
        ui.add_space(4.0);
        match app.view.clone() {
            View::Catalog => catalog::show(app, ui),
            View::Game(id) => game::show(app, ui, &id),
            View::Settings => settings::show(app, ui),
        }
    });
}

fn top_bar(app: &mut RadApp, ctx: &egui::Context) {
    egui::TopBottomPanel::top("radapp-top").show(ctx, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("RAD")
                    .color(theme::ACCENT)
                    .size(21.0)
                    .strong(),
            );
            ui.label(egui::RichText::new("APP").size(21.0).strong());
            ui.label(
                egui::RichText::new(" загрузчик русификаторов")
                    .color(theme::TEXT_DIM)
                    .size(12.5),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let in_settings = app.view == View::Settings;
                let title = if in_settings {
                    "Каталог"
                } else {
                    "Настройки"
                };
                if ui.button(title).clicked() {
                    app.view = if in_settings {
                        View::Catalog
                    } else {
                        View::Settings
                    };
                }
                let busy = app.task.is_some();
                if ui
                    .add_enabled(!busy, egui::Button::new("Обновить каталог"))
                    .clicked()
                {
                    app.refresh_catalog();
                }
                let search = ui.add(
                    egui::TextEdit::singleline(&mut app.search)
                        .hint_text("Поиск игры…")
                        .desired_width(220.0),
                );
                if search.changed() && app.view != View::Catalog {
                    app.view = View::Catalog;
                }
            });
        });
        ui.add_space(6.0);
    });
}

fn bottom_bar(app: &mut RadApp, ctx: &egui::Context) {
    egui::TopBottomPanel::bottom("radapp-bottom").show(ctx, |ui| {
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            if let Some(task) = &app.task {
                ui.label(
                    egui::RichText::new(format!("{} —", task.label))
                        .small()
                        .color(theme::TEXT_DIM),
                );
                let bytes = human_bytes(task.bytes);
                let speed = if task.speed_bps > 0.0 {
                    format!(" — {}/с", human_bytes(task.speed_bps as u64))
                } else {
                    String::new()
                };
                let text = format!("{}: {}{}", task.phase, bytes, speed);
                let bar = match task.total.filter(|t| *t > 0) {
                    Some(total) => {
                        egui::ProgressBar::new(task.bytes as f32 / total as f32).text(text)
                    }
                    None => egui::ProgressBar::new(0.0).animate(true).text(text),
                };
                ui.add(bar.desired_width(360.0));
            } else if let Some(toast) = &app.toast {
                let (mark, color) = if toast.error {
                    ("Ошибка", theme::ERR)
                } else {
                    ("Готово", theme::OK_GREEN)
                };
                ui.label(egui::RichText::new(mark).color(color).strong());
                let text = if toast.text.chars().count() > 110 {
                    let mut short: String = toast.text.chars().take(110).collect();
                    short.push('…');
                    short
                } else {
                    toast.text.clone()
                };
                ui.label(egui::RichText::new(text).color(theme::TEXT_DIM).size(12.5));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(m) = &app.manifest {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} • {}",
                            plural_ru(m.games.len(), "игра", "игры", "игр"),
                            plural_ru(
                                m.total_localizations(),
                                "русификатор",
                                "русификатора",
                                "русификаторов"
                            ),
                        ))
                        .small()
                        .color(theme::TEXT_DIM),
                    );
                } else if app.catalog_error.is_some() {
                    ui.label(
                        egui::RichText::new("каталог не загружен")
                            .small()
                            .color(theme::ERR),
                    );
                }
                if !app.installed.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("установлено: {}", app.installed.len()))
                            .small()
                            .color(theme::ACCENT),
                    );
                }
            });
        });
        ui.add_space(5.0);
    });
}

/// Человекочитаемый размер: «12,5 МБ».
pub fn human_bytes(value: u64) -> String {
    let f = value as f64;
    if value >= 1024 * 1024 * 1024 {
        format!("{:.2} ГБ", f / 1_073_741_824.0)
    } else if value >= 1024 * 1024 {
        format!("{:.1} МБ", f / 1_048_576.0)
    } else if value >= 1024 {
        format!("{:.1} КБ", f / 1024.0)
    } else {
        format!("{value} Б")
    }
}

/// Русская плюрализация: plural_ru(3, "игра", "игры", "игр") → «3 игры».
pub fn plural_ru(n: usize, one: &str, few: &str, many: &str) -> String {
    let n10 = n % 10;
    let n100 = n % 100;
    let word = if n10 == 1 && n100 != 11 {
        one
    } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
        few
    } else {
        many
    };
    format!("{n} {word}")
}
