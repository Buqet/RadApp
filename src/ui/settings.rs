//! Настройки: каталог, Steam, данные приложения, о программе.

use crate::app::RadApp;
use crate::paths::DEFAULT_CATALOG_URL;
use crate::theme;
use crate::ui::plural_ru;
use eframe::egui;

pub fn show(app: &mut RadApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.label(egui::RichText::new("Настройки").size(23.0).strong());
            ui.add_space(8.0);

            // Каталог.
            egui::Frame::group(ui.style())
                .fill(theme::CARD)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Каталог русификаторов").strong());
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "URL файла manifest.json. По умолчанию — каталог в репозитории RadApp.",
                        )
                        .color(theme::TEXT_DIM)
                        .size(12.5),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.config.catalog_url)
                            .hint_text("https://…")
                            .desired_width(560.0),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Сохранить и обновить").clicked() {
                            app.save_config();
                            app.refresh_catalog();
                        }
                        if ui.button("Сбросить").clicked() {
                            app.config.catalog_url = DEFAULT_CATALOG_URL.to_string();
                            app.save_config();
                            app.refresh_catalog();
                        }
                    });
                });
            ui.add_space(4.0);

            // Steam.
            egui::Frame::group(ui.style())
                .fill(theme::CARD)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Steam").strong());
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Путь к Steam — необязательно. Если пусто, RadApp проверит стандартные \
                             места установки и библиотеки из libraryfolders.vdf.",
                        )
                        .color(theme::TEXT_DIM)
                        .size(12.5),
                    );
                    let edit = app.config.steam_root.get_or_insert_with(String::new);
                    let resp = ui.add(
                        egui::TextEdit::singleline(edit)
                            .hint_text("Например: C:\\Program Files (x86)\\Steam")
                            .desired_width(560.0),
                    );
                    if resp.lost_focus() {
                        app.config.steam_root = if edit.trim().is_empty() {
                            None
                        } else {
                            Some(edit.trim().to_string())
                        };
                        // Путь изменился — пересматриваем кэш автопоиска.
                        app.steam_hits.clear();
                        app.save_config();
                    }
                });
            ui.add_space(4.0);

            // Данные приложения.
            let paths = [
                ("папка данных", &app.paths.data_dir),
                ("кэш русификаторов", &app.paths.cache_dir),
                ("бэкапы заменённых файлов", &app.paths.backup_dir),
                ("список установленных", &app.paths.installed_file),
                ("конфигурация", &app.paths.config_file),
            ];
            egui::Frame::group(ui.style())
                .fill(theme::CARD)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Данные приложения").strong());
                    ui.add_space(4.0);
                    for (name, path) in paths {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{name}:"))
                                    .small()
                                    .color(theme::TEXT_DIM),
                            );
                            ui.label(
                                egui::RichText::new(path.display().to_string())
                                    .monospace()
                                    .size(12.0),
                            );
                        });
                    }
                });
            ui.add_space(4.0);

            // О программе.
            egui::Frame::group(ui.style())
                .fill(theme::CARD)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("О программе").strong());
                    ui.add_space(4.0);
                    ui.label(format!("RadApp v{}", env!("CARGO_PKG_VERSION")));
                    ui.label(
                        egui::RichText::new(
                            "Загрузчик русификаторов для игр. Каталог русификаторов живёт \
                             в репозитории проекта.",
                        )
                        .color(theme::TEXT_DIM)
                        .size(12.5),
                    );
                    ui.add_space(4.0);
                    ui.hyperlink_to("github.com/Buqet/RadApp", "https://github.com/Buqet/RadApp");
                    if let Some(m) = &app.manifest {
                        ui.label(
                            egui::RichText::new(plural_ru(
                                m.games.len(),
                                "игра в каталоге",
                                "игры в каталоге",
                                "игр в каталоге",
                            ))
                            .small()
                            .color(theme::TEXT_DIM),
                        );
                    }
                });
        });
}
