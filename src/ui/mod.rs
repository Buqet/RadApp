//! Интерфейс RadApp на Rune: каталог, карточка игры и настройки.

use crate::app::{RadApp, Toast, View};
use crate::local_games::{LocalGame, LocalLocalization};
use crate::manifest::{ArchiveFormat, CatalogGame, Localization};
use crate::worker::Job;
use rune::{
    col, el, row, text, text_input, Cx, El, ScrollSpec, SurfaceFit, TextEdit, TextStyle, Tx,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Clone, Copy)]
struct Palette {
    bg: rune::Color,
    panel: rune::Color,
    card: rune::Color,
    border: rune::Color,
    text: rune::Color,
    muted: rune::Color,
    accent: rune::Color,
    green: rune::Color,
    yellow: rune::Color,
    red: rune::Color,
}

fn palette() -> Palette {
    let color = |value| rune::color::hex(value).expect("valid RadApp palette color");
    Palette {
        bg: color("#151419"),
        panel: color("#1b1a20"),
        card: color("#1f1d24"),
        border: color("#393640"),
        text: color("#e4e2e9"),
        muted: color("#a29ea8"),
        accent: color("#ee543e"),
        green: color("#7ec879"),
        yellow: color("#f2b842"),
        red: color("#ff6456"),
    }
}

fn label(value: impl Into<String>, size: f32, weight: f32, color: rune::Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(color)
        .wrap()
}

fn card(children: impl IntoIterator<Item = El>) -> El {
    let p = palette();
    col()
        .w_full()
        .gap(7.0)
        .padding(14.0)
        .fill(p.card)
        .radius(10.0)
        .border(1.0, p.border)
        .children(children)
}

fn button<F>(key: &str, title: &str, primary: bool, action: F) -> El
where
    F: Fn(&mut RadApp, &mut Tx) + 'static,
{
    let p = palette();
    let fill = if primary { p.accent } else { p.panel };
    let ink = if primary { rune::Color::WHITE } else { p.text };
    el().key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .h(34.0)
        .px(12.0)
        .center()
        .radius(7.0)
        .fill(fill)
        .hover(fill.mix(rune::Color::WHITE, 0.08))
        .press(fill.mix(rune::Color::BLACK, 0.12))
        .on_press_tx(action)
        .child(label(title.to_owned(), 13.5, 600.0, ink).a11y_hidden())
}

pub fn view(app: &RadApp, _cx: &mut Cx<RadApp>) -> El {
    let p = palette();
    col()
        .key("radapp-root")
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(top_bar(app))
        .child(
            col()
                .key("radapp-content")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .padding(18.0)
                .gap(10.0)
                .fill(p.bg)
                .child(match app.view.clone() {
                    View::Catalog => catalog_view(app),
                    View::Game(id) => game_view(app, &id),
                    View::LocalGame(id) => local_game_view(app, &id),
                    View::Settings => settings_view(app),
                }),
        )
        .child(bottom_bar(app))
}

fn brand_logo(app: &RadApp) -> El {
    if let Some(image) = &app.logo_image {
        return el()
            .key("radapp-logo-image")
            .size(128.0, 44.0)
            .pixels_fit(image.pixels(), SurfaceFit::Fit);
    }
    let p = palette();
    row()
        .gap(0.0)
        .child(label("RAD", 21.0, 800.0, p.accent))
        .child(label("APP", 21.0, 800.0, p.text))
}

fn top_bar(app: &RadApp) -> El {
    let p = palette();
    let settings = app.view == View::Settings;
    let search = text_input(&app.search_edit, TextStyle::new(14.0, 400.0))
        .key("search")
        .label("Поиск игр")
        .single_line()
        .w(250.0)
        .h(36.0)
        .padding(8.0)
        .radius(7.0)
        .fill(p.card)
        .border(1.0, p.border)
        .placeholder("Поиск игры…", p.muted)
        .on_edit(|s: &mut RadApp| &mut s.search_edit);

    row()
        .key("radapp-header")
        .w_full()
        .h(58.0)
        .px(18.0)
        .center_y()
        .justify_between()
        .fill(p.panel)
        .child(
            row()
                .key("brand")
                .center_y()
                .gap(8.0)
                .child(brand_logo(app))
                .child(label("загрузчик русификаторов", 12.5, 400.0, p.muted)),
        )
        .child(
            row()
                .key("header-actions")
                .center_y()
                .gap(8.0)
                .child(search)
                .child(button(
                    "refresh-catalog",
                    "Обновить каталог",
                    false,
                    |s, _| s.refresh_catalog(),
                ))
                .child(button(
                    "toggle-settings",
                    if settings {
                        "Каталог"
                    } else {
                        "Настройки"
                    },
                    settings,
                    |s, _| {
                        s.view = if s.view == View::Settings {
                            View::Catalog
                        } else {
                            View::Settings
                        };
                    },
                )),
        )
}

fn catalog_view(app: &RadApp) -> El {
    let p = palette();
    let mut sections = Vec::new();
    if app.local_games.is_empty() {
        sections.push(card([
            label("Локальные пакеты Games", 17.0, 700.0, p.text),
            label(
                "Подготовьте каталог Games/<игра>/ с cover.jpg, info.soml и local.rad, затем пересоберите RadApp.",
                12.5,
                400.0,
                p.muted,
            ),
        ]));
    } else {
        sections.push(label("Встроенные локализации", 18.0, 700.0, p.text));
        let query = app.search_edit.text.trim().to_lowercase();
        let games = app
            .local_games
            .iter()
            .filter(|game| {
                query.is_empty()
                    || game.title.to_lowercase().contains(&query)
                    || game.id.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        if games.is_empty() {
            sections.push(card([label(
                "Встроенные игры не найдены по запросу.",
                13.0,
                400.0,
                p.muted,
            )]));
        } else {
            sections.push(
                col()
                    .key("embedded-games")
                    .w_full()
                    .gap(8.0)
                    .children(games.into_iter().map(|game| local_game_card(app, game))),
            );
        }
    }
    if !app.local_game_warnings.is_empty() {
        let warnings = app
            .local_game_warnings
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>();
        sections.push(card(
            std::iter::once(label(
                "Некоторые папки Games не подключены",
                14.0,
                700.0,
                p.yellow,
            ))
            .chain(
                warnings
                    .into_iter()
                    .map(|warning| label(warning, 12.0, 400.0, p.muted)),
            ),
        ));
    }
    sections.push(remote_catalog_view(app));
    col().w_full().gap(12.0).children(sections)
}

fn local_game_card(app: &RadApp, game: &LocalGame) -> El {
    let p = palette();
    let id = game.id.clone();
    let game_versions = game
        .localizations
        .iter()
        .map(|localization| format!("v{}", localization.game_version))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let translation_versions = game
        .localizations
        .iter()
        .map(|localization| format!("v{}", localization.version))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut details = vec![
        label(&game.title, 17.0, 700.0, p.text),
        label(
            format!("Для игры: {}", game_versions.join(", ")),
            12.5,
            500.0,
            p.muted,
        ),
        label(
            format!("Версия перевода: {}", translation_versions.join(", ")),
            12.5,
            400.0,
            p.muted,
        ),
    ];
    if let Some(record) = app.installed_for(&game.id) {
        details.push(label(
            format!("Установлен перевод v{}", record.version),
            12.5,
            600.0,
            p.green,
        ));
    }
    card([row()
        .key(format!("embedded-game-row-{}", game.id))
        .w_full()
        .center_y()
        .gap(12.0)
        .child(cover_thumb(app, &game.id, 76.0, 104.0))
        .child(col().grow(1.0).gap(4.0).children(details))
        .child(button(
            &format!("open-local-game-{}", game.id),
            "Открыть →",
            true,
            move |state, _| {
                let selected = state
                    .local_games
                    .iter()
                    .find(|candidate| candidate.id == id)
                    .cloned();
                if let Some(game) = selected {
                    state.open_local_game(&game);
                }
            },
        ))])
}

fn cover_thumb(app: &RadApp, game_id: &str, width: f32, height: f32) -> El {
    let p = palette();
    let frame = el()
        .key(format!("cover-{game_id}"))
        .size(width, height)
        .radius(6.0)
        .fill(p.panel);
    if let Some(image) = app.cover_images.get(game_id) {
        frame.pixels_fit(image.pixels(), SurfaceFit::Fill)
    } else {
        frame
    }
}

fn remote_catalog_view(app: &RadApp) -> El {
    let p = palette();
    if app.manifest.is_none() {
        if let Some(error) = &app.catalog_error {
            let error = error.clone();
            return card([
                label("Не удалось загрузить каталог", 18.0, 700.0, p.red),
                label(error, 13.0, 400.0, p.muted),
                button("retry-catalog", "Повторить", true, |s, _| {
                    s.refresh_catalog()
                }),
            ]);
        }
        return card([
            label("Загрузка каталога…", 17.0, 600.0, p.text),
            label(
                "Подключаемся к каталогу русификаторов.",
                13.0,
                400.0,
                p.muted,
            ),
        ]);
    }

    let Some(manifest) = &app.manifest else {
        return col();
    };
    if manifest.games.is_empty() {
        return card([
            label("Каталог пока пуст", 18.0, 700.0, p.text),
            label(
                "Добавьте игры и русификаторы в localizations/manifest.json, затем обновите каталог.",
                13.0,
                400.0,
                p.muted,
            ),
            button("open-repository", "Открыть репозиторий", false, |_, tx| {
                let _ = tx.open_url("https://github.com/Buqet/RadApp");
            }),
        ]);
    }

    let games = manifest.search(app.search_edit.text.trim());
    if games.is_empty() {
        return card([label("По запросу ничего не найдено", 14.0, 500.0, p.muted)]);
    }

    col()
        .key("game-catalog")
        .w_full()
        .gap(8.0)
        .children(games.into_iter().map(|game| {
            let game_id = game.id.clone();
            let installed = app.installed_for(&game.id).map(|r| r.version.clone());
            let mut details = vec![
                label(&game.title, 17.0, 700.0, p.text),
                label(
                    format!(
                        "{}{}{}",
                        game.publisher.as_deref().unwrap_or(""),
                        if game.publisher.is_some() && game.steam_appid.is_some() {
                            " · "
                        } else {
                            ""
                        },
                        game.steam_appid
                            .map(|id| format!("Steam AppID {id}"))
                            .unwrap_or_default()
                    ),
                    12.5,
                    400.0,
                    p.muted,
                ),
                label(
                    plural_ru(
                        game.localizations.len(),
                        "русификатор",
                        "русификатора",
                        "русификаторов",
                    ),
                    12.5,
                    400.0,
                    p.muted,
                ),
            ];
            if let Some(version) = installed {
                details.push(label(
                    format!("Установлен v{version}"),
                    12.5,
                    600.0,
                    p.green,
                ));
            }
            card([row()
                .key(format!("game-row-{}", game.id))
                .w_full()
                .center_y()
                .justify_between()
                .gap(12.0)
                .children(details)
                .child(button(
                    &format!("open-game-{}", game.id),
                    "Открыть →",
                    true,
                    move |s, _| {
                        if let Some(game) =
                            s.manifest.as_ref().and_then(|m| m.game(&game_id)).cloned()
                        {
                            s.open_game(&game);
                        }
                    },
                ))])
        }))
}

fn local_game_view(app: &RadApp, game_id: &str) -> El {
    let p = palette();
    let Some(game) = app
        .local_games
        .iter()
        .find(|candidate| candidate.id == game_id)
        .cloned()
    else {
        return card([
            label("Встроенный пакет не найден.", 14.0, 500.0, p.muted),
            button(
                "back-to-catalog",
                "← Каталог",
                false,
                |state, _| state.view = View::Catalog,
            ),
        ]);
    };

    let current_dir = app
        .config
        .manual_dirs
        .get(&game.id)
        .map(|path| path.trim().to_owned())
        .filter(|path| !path.is_empty())
        .or_else(|| {
            app.steam_hits
                .get(&game.id)
                .and_then(|hit| hit.as_ref())
                .map(|path| path.display().to_string())
        });
    let have_dir = current_dir.is_some();
    let game_versions = game
        .localizations
        .iter()
        .map(|localization| format!("v{}", localization.game_version))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut sections = vec![
        button(
            "back-to-catalog",
            "← Каталог",
            false,
            |state, _| state.view = View::Catalog,
        ),
        card([row()
            .w_full()
            .center_y()
            .gap(14.0)
            .child(cover_thumb(app, &game.id, 150.0, 206.0))
            .child(
                col()
                    .grow(1.0)
                    .gap(6.0)
                    .child(label(&game.title, 23.0, 750.0, p.text))
                    .child(label(
                        format!(
                            "Перевод рассчитан на игру версии {}",
                            game_versions.join(", ")
                        ),
                        13.0,
                        500.0,
                        p.accent,
                    ))
                    .child(label(
                        format!("Доступно локализаций: {}", game.localizations.len()),
                        12.5,
                        400.0,
                        p.muted,
                    )),
            )]),
    ];
    sections.push(local_folder_card(app, &game, current_dir.as_deref()));
    sections.push(label("Локализации", 18.0, 700.0, p.text));
    sections.extend(
        game.localizations
            .iter()
            .map(|localization| local_localization_card(app, &game, localization, have_dir)),
    );
    col().w_full().gap(9.0).children(sections)
}

fn local_folder_card(app: &RadApp, game: &LocalGame, current_dir: Option<&str>) -> El {
    let p = palette();
    let game_id = game.id.clone();
    let path_input = text_input(&app.path_edit, TextStyle::new(13.0, 400.0))
        .key("game-folder-path")
        .label("Папка игры")
        .single_line()
        .w_full()
        .h(38.0)
        .padding(8.0)
        .radius(7.0)
        .fill(p.bg)
        .border(1.0, p.border)
        .placeholder("Например: D:\\Games\\Slime Rancher", p.muted)
        .on_edit(|state: &mut RadApp| &mut state.path_edit);
    let mut actions = Vec::new();
    if game.steam_appid.is_some() {
        let game_for_steam = game.clone();
        actions.push(button(
            "find-steam-game",
            "Найти через Steam",
            false,
            move |state, _| {
                let found = state.recheck_local_steam(&game_for_steam);
                state.toast = Some(match found {
                    Some(app) => Toast {
                        text: format!("Найдено в Steam: {} — {}", app.name, app.path.display()),
                        error: false,
                    },
                    None => Toast {
                        text: "Steam: игра не найдена".into(),
                        error: true,
                    },
                });
            },
        ));
    }
    #[cfg(windows)]
    {
        let browse_id = game_id.clone();
        actions.push(button(
            "browse-game-folder",
            "Выбрать папку…",
            false,
            move |state, _| {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Выберите папку игры")
                    .pick_folder()
                {
                    state.path_edit = TextEdit::new(path.display().to_string());
                    state.save_game_path(&browse_id);
                }
            },
        ));
    }
    actions.push(button(
        "save-game-folder",
        "Сохранить путь",
        true,
        move |state, _| state.save_game_path(&game_id),
    ));
    card([
        label("Папка игры", 15.0, 700.0, p.text),
        label(
            current_dir
                .map(|path| format!("Указана: {path}"))
                .unwrap_or_else(|| "Не найдена — выберите папку игры перед установкой.".into()),
            12.5,
            400.0,
            if current_dir.is_some() {
                p.green
            } else {
                p.muted
            },
        ),
        path_input,
        row().w_full().gap(8.0).children(actions),
    ])
}

fn local_localization_card(
    app: &RadApp,
    game: &LocalGame,
    loc: &LocalLocalization,
    have_dir: bool,
) -> El {
    let p = palette();
    let installed = app
        .installed_for(&game.id)
        .map(|record| (record.loc_id.clone(), record.version.clone()));
    let installed_this = installed.as_ref().is_some_and(|(id, _)| id == &loc.id);
    let other_version = installed
        .as_ref()
        .filter(|(id, _)| id != &loc.id)
        .map(|(_, version)| version.clone());
    let busy = app.task.is_some();
    let key = format!("{}-{}", game.id, loc.id);
    let mut rows = vec![row()
        .center_y()
        .gap(7.0)
        .child(label(
            format!("Перевод v{}", loc.version),
            15.0,
            700.0,
            p.accent,
        ))
        .child(label(
            loc.title.as_deref().unwrap_or(""),
            14.0,
            600.0,
            p.text,
        ))];
    rows.push(label(
        format!("Для версии игры v{}", loc.game_version),
        13.0,
        500.0,
        p.text,
    ));
    if let Some(source) = loc.source.as_deref() {
        rows.push(label(format!("Источник: {source}"), 12.0, 400.0, p.muted));
    }
    if let Some(description) = loc.description.as_deref() {
        rows.push(label(description, 13.0, 400.0, p.muted));
    }
    if !loc.required_files.is_empty() {
        rows.push(label(
            format!("Проверит файлы: {}", loc.required_files.join(", ")),
            12.0,
            400.0,
            p.muted,
        ));
    }
    if let (Some(path), Some(needle)) = (&loc.version_file, &loc.version_contains) {
        rows.push(label(
            format!("Проверка версии: {path} содержит «{needle}»"),
            12.0,
            400.0,
            p.muted,
        ));
    }
    if let Some(version) = other_version {
        rows.push(label(
            format!("Установлен другой перевод v{version}"),
            12.0,
            500.0,
            p.yellow,
        ));
    }

    let mut actions = Vec::new();
    if installed_this {
        let confirmed = app
            .confirm_uninstall
            .as_ref()
            .is_some_and(|(game_id, loc_id)| game_id == &game.id && loc_id == &loc.id);
        if confirmed {
            let game_id = game.id.clone();
            actions.push(button(
                &format!("confirm-uninstall-{key}"),
                "Точно удалить?",
                false,
                move |state, _| {
                    if state.task.is_some() {
                        return;
                    }
                    if let Some(record) = state.installed_for(&game_id).cloned() {
                        state.start_task("Удаление русификатора");
                        state.send_job(Job::Uninstall { record });
                    }
                    state.confirm_uninstall = None;
                },
            ));
            actions.push(button(
                &format!("cancel-uninstall-{key}"),
                "Отмена",
                false,
                |state, _| state.confirm_uninstall = None,
            ));
        } else {
            let game_id = game.id.clone();
            let loc_id = loc.id.clone();
            actions.push(button(
                &format!("uninstall-{key}"),
                "Удалить",
                false,
                move |state, _| {
                    if !busy {
                        state.confirm_uninstall = Some((game_id.clone(), loc_id.clone()));
                    }
                },
            ));
        }
    }
    let game_copy = game.clone();
    let localization = loc.clone();
    actions.push(button(
        &format!("install-local-rad-{key}"),
        if installed_this {
            "Переустановить после удаления"
        } else if installed.is_some() {
            "Удалить текущий перевод первым"
        } else {
            "Установить"
        },
        true,
        move |state, _| {
            if state.task.is_some() {
                return;
            }
            if state.installed_for(&game_copy.id).is_some() {
                state.toast = Some(Toast {
                    text: "Сначала нажмите «Удалить» у установленной локализации, затем установите новую.".into(),
                    error: true,
                });
                return;
            }
            if !have_dir {
                return;
            }
            if let Some(game_dir) = state.local_game_dir(&game_copy) {
                let extension = if localization.format == ArchiveFormat::Zip {
                    "zip"
                } else {
                    "raw"
                };
                let cache_file = state
                    .paths
                    .cache_file(&game_copy.id, &localization.id, extension);
                state.start_task(format!("{} v{}", game_copy.title, localization.version));
                state.send_job(Job::InstallLocal(crate::worker::LocalInstall {
                    game_id: game_copy.id.clone(),
                    game_title: game_copy.title.clone(),
                    game_dir,
                    loc: localization.clone(),
                    cache_file,
                }));
            }
        },
    ));
    rows.push(row().w_full().gap(8.0).children(actions));
    card(rows).key(format!("localization-{key}"))
}

fn game_view(app: &RadApp, game_id: &str) -> El {
    let p = palette();
    let Some(game) = app.manifest.as_ref().and_then(|m| m.game(game_id)).cloned() else {
        return card([
            label("Игра больше не найдена в каталоге.", 14.0, 500.0, p.muted),
            button("back-to-catalog", "← Каталог", false, |s, _| {
                s.view = View::Catalog
            }),
        ]);
    };

    let current_dir = app
        .config
        .manual_dirs
        .get(&game.id)
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .or_else(|| {
            app.steam_hits
                .get(&game.id)
                .and_then(|hit| hit.as_ref())
                .map(|path| path.display().to_string())
        });
    let have_dir = current_dir.is_some();
    let mut sections = vec![
        button("back-to-catalog", "← Каталог", false, |s, _| {
            s.view = View::Catalog
        }),
        label(&game.title, 24.0, 750.0, p.text),
    ];
    if let Some(details) = game.publisher.as_deref() {
        sections.push(label(details, 13.0, 400.0, p.muted));
    }
    if let Some(appid) = game.steam_appid {
        sections.push(label(format!("Steam AppID: {appid}"), 12.5, 400.0, p.muted));
    }
    if let Some(note) = game.note.as_deref() {
        sections.push(label(note, 13.0, 400.0, p.muted));
    }
    sections.push(folder_card(app, &game, current_dir.as_deref()));
    sections.push(label("Русификаторы", 18.0, 700.0, p.text));
    if game.localizations.is_empty() {
        sections.push(card([label(
            "Для этой игры пока нет русификаторов.",
            13.0,
            400.0,
            p.muted,
        )]));
    } else {
        sections.extend(
            game.localizations
                .iter()
                .map(|loc| localization_card(app, &game, loc, have_dir)),
        );
    }
    col().w_full().gap(9.0).children(sections)
}

fn folder_card(app: &RadApp, game: &CatalogGame, current_dir: Option<&str>) -> El {
    let p = palette();
    let game_id = game.id.clone();
    let path_input = text_input(&app.path_edit, TextStyle::new(13.0, 400.0))
        .key("game-folder-path")
        .label("Папка игры")
        .single_line()
        .w_full()
        .h(38.0)
        .padding(8.0)
        .radius(7.0)
        .fill(p.bg)
        .border(1.0, p.border)
        .placeholder("Например: D:\\Games\\Slime Rancher", p.muted)
        .on_edit(|s: &mut RadApp| &mut s.path_edit);

    let mut actions = Vec::new();
    if game.steam_appid.is_some() {
        actions.push(button(
            "find-steam-game",
            "Найти через Steam",
            false,
            {
                let game = game.clone();
                move |s, _| {
                    let found = s.recheck_steam(&game);
                    s.toast = Some(match found {
                        Some(steam_app) => Toast {
                            text: format!(
                                "Найдено в Steam: {} (AppID {}): {}",
                                steam_app.name,
                                steam_app.appid,
                                steam_app.path.display()
                            ),
                            error: false,
                        },
                        None => Toast {
                            text: "Steam: игра не найдена".into(),
                            error: true,
                        },
                    });
                }
            },
        ));
    }
    #[cfg(windows)]
    {
        let browse_game_id = game_id.clone();
        actions.push(button(
            "browse-game-folder",
            "Выбрать папку…",
            false,
            move |s, _| {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Выберите папку игры")
                    .pick_folder()
                {
                    s.path_edit = TextEdit::new(path.display().to_string());
                    s.save_game_path(&browse_game_id);
                }
            },
        ));
    }
    actions.push(button(
        "save-game-folder",
        "Сохранить путь",
        true,
        move |s, _| s.save_game_path(&game_id),
    ));

    card([
        label("Папка игры", 15.0, 700.0, p.text),
        label(
            current_dir
                .map(|path| format!("Найдена: {path}"))
                .unwrap_or_else(|| {
                    "Не найдена — укажите путь вручную или найдите игру через Steam.".to_owned()
                }),
            12.5,
            400.0,
            if current_dir.is_some() {
                p.green
            } else {
                p.muted
            },
        ),
        path_input,
        row().w_full().gap(8.0).children(actions),
    ])
}

fn localization_card(app: &RadApp, game: &CatalogGame, loc: &Localization, have_dir: bool) -> El {
    let p = palette();
    let installed = app
        .installed_for(&game.id)
        .map(|record| (record.loc_id.clone(), record.version.clone()));
    let installed_this = installed.as_ref().is_some_and(|(id, _)| id == &loc.id);
    let other_version = installed
        .as_ref()
        .filter(|(id, _)| id != &loc.id)
        .map(|(_, version)| version.clone());
    let busy = app.task.is_some();
    let key_prefix = format!("{}-{}", game.id, loc.id);
    let mut rows = vec![row()
        .center_y()
        .gap(7.0)
        .child(label(format!("v{}", loc.version), 15.0, 700.0, p.accent))
        .child(label(
            loc.title.as_deref().unwrap_or(""),
            14.0,
            600.0,
            p.text,
        ))
        .child(label(
            loc.source.as_deref().unwrap_or(""),
            12.0,
            400.0,
            p.muted,
        ))];
    if let Some(description) = loc.description.as_deref() {
        rows.push(label(description, 13.0, 400.0, p.muted));
    }
    let mut metadata = vec![label(
        match loc.format {
            ArchiveFormat::Zip => "ZIP archive",
            ArchiveFormat::Raw => "Single file",
        },
        12.0,
        400.0,
        p.muted,
    )];
    if let Some(size) = loc.size_bytes {
        metadata.push(label(human_bytes(size), 12.0, 400.0, p.muted));
    }
    if let Some(date) = loc.date.as_deref() {
        metadata.push(label(format!("Дата: {date}"), 12.0, 400.0, p.muted));
    }
    if let Some(version) = other_version {
        metadata.push(label(
            format!("Установлена другая версия: v{version}"),
            12.0,
            500.0,
            p.yellow,
        ));
    }
    rows.push(row().gap(10.0).children(metadata));

    let mut actions = Vec::new();
    if installed_this {
        let confirmed = app
            .confirm_uninstall
            .as_ref()
            .is_some_and(|(g, l)| g == &game.id && l == &loc.id);
        if confirmed {
            let gid = game.id.clone();
            let game_title = game.title.clone();
            let localization_version = loc.version.clone();
            actions.push(button(
                &format!("confirm-uninstall-{key_prefix}"),
                "Точно удалить?",
                false,
                move |s, _| {
                    if s.task.is_some() {
                        return;
                    }
                    if let Some(record) = s.installed_for(&gid).cloned() {
                        s.start_task(format!("Удаление: {game_title} v{localization_version}"));
                        s.send_job(Job::Uninstall { record });
                    }
                    s.confirm_uninstall = None;
                },
            ));
            actions.push(button(
                &format!("cancel-uninstall-{key_prefix}"),
                "Отмена",
                false,
                |s, _| s.confirm_uninstall = None,
            ));
        } else {
            let gid = game.id.clone();
            let lid = loc.id.clone();
            actions.push(button(
                &format!("uninstall-{key_prefix}"),
                "Удалить",
                false,
                move |s, _| {
                    if !busy {
                        s.confirm_uninstall = Some((gid.clone(), lid.clone()));
                    }
                },
            ));
        }
    }

    let download_game = game.clone();
    let download_loc = loc.clone();
    actions.push(button(
        &format!("download-localization-{key_prefix}"),
        "Скачать архив",
        false,
        move |s, _| {
            if s.task.is_some() {
                return;
            }
            let dest = download_dest(&download_game, &download_loc);
            s.start_task(format!(
                "Скачивание: {} v{}",
                download_game.title, download_loc.version
            ));
            s.send_job(Job::Download {
                url: download_loc.url.clone(),
                dest,
                sha256: download_loc.sha256.clone(),
            });
        },
    ));

    let install_label = if installed_this {
        "Переустановить"
    } else if installed.is_some() {
        "Установить вместо текущего"
    } else {
        "Установить"
    };
    let install_game = game.clone();
    let install_loc = loc.clone();
    actions.push(button(
        &format!("install-localization-{key_prefix}"),
        install_label,
        true,
        move |s, _| {
            if s.task.is_some() || !have_dir {
                return;
            }
            if let Some(dir) = s.game_dir(&install_game) {
                let ext = if install_loc.format == ArchiveFormat::Zip {
                    "zip"
                } else {
                    "raw"
                };
                let cache_file = s.paths.cache_file(&install_game.id, &install_loc.id, ext);
                s.start_task(format!("{} v{}", install_game.title, install_loc.version));
                s.send_job(Job::Install {
                    game_id: install_game.id.clone(),
                    game_dir: dir,
                    loc: install_loc.clone(),
                    cache_file,
                });
            }
        },
    ));
    rows.push(row().w_full().gap(8.0).children(actions));
    card(rows).key(format!("localization-{key_prefix}"))
}

fn settings_view(app: &RadApp) -> El {
    let p = palette();
    let catalog_input = text_input(&app.catalog_url_edit, TextStyle::new(13.0, 400.0))
        .key("catalog-url")
        .label("URL каталога")
        .single_line()
        .w_full()
        .h(38.0)
        .padding(8.0)
        .radius(7.0)
        .fill(p.bg)
        .border(1.0, p.border)
        .placeholder("https://…/manifest.json", p.muted)
        .on_edit(|s: &mut RadApp| &mut s.catalog_url_edit);
    let steam_input = text_input(&app.steam_root_edit, TextStyle::new(13.0, 400.0))
        .key("steam-root")
        .label("Папка Steam")
        .single_line()
        .w_full()
        .h(38.0)
        .padding(8.0)
        .radius(7.0)
        .fill(p.bg)
        .border(1.0, p.border)
        .placeholder("Например: C:\\Program Files (x86)\\Steam", p.muted)
        .on_edit(|s: &mut RadApp| &mut s.steam_root_edit);

    let mut paths = vec![
        label(
            format!("Папка данных: {}", app.paths.data_dir.display()),
            12.0,
            400.0,
            p.muted,
        ),
        label(
            format!("Кэш русификаторов: {}", app.paths.cache_dir.display()),
            12.0,
            400.0,
            p.muted,
        ),
        label(
            format!("Бэкапы: {}", app.paths.backup_dir.display()),
            12.0,
            400.0,
            p.muted,
        ),
        label(
            format!("Файл установок: {}", app.paths.installed_file.display()),
            12.0,
            400.0,
            p.muted,
        ),
        label(
            format!("Конфигурация: {}", app.paths.config_file.display()),
            12.0,
            400.0,
            p.muted,
        ),
    ];
    paths.push(button(
        "open-project-repository",
        "Открыть GitHub RadApp",
        false,
        |_, tx| {
            let _ = tx.open_url("https://github.com/Buqet/RadApp");
        },
    ));
    col()
        .w_full()
        .gap(10.0)
        .child(label("Настройки", 24.0, 750.0, p.text))
        .child(card([
            label("Каталог русификаторов", 15.0, 700.0, p.text),
            label(
                "URL файла manifest.json. После сохранения RadApp загрузит каталог заново.",
                12.5,
                400.0,
                p.muted,
            ),
            catalog_input,
            row()
                .gap(8.0)
                .child(button(
                    "save-settings",
                    "Сохранить и обновить",
                    true,
                    |s, _| {
                        s.sync_settings_edits();
                        s.save_config();
                        s.refresh_catalog();
                    },
                ))
                .child(button("reset-catalog", "Сбросить URL", false, |s, _| {
                    s.catalog_url_edit = TextEdit::new(crate::paths::DEFAULT_CATALOG_URL);
                    s.config.catalog_url = crate::paths::DEFAULT_CATALOG_URL.to_owned();
                    s.save_config();
                    s.refresh_catalog();
                })),
        ]))
        .child(card([
            label("Steam", 15.0, 700.0, p.text),
            label(
                "Необязательный путь к папке Steam. Если поле пустое, RadApp проверит стандартные пути и библиотеки Steam.",
                12.5,
                400.0,
                p.muted,
            ),
            steam_input,
            button("save-steam-path", "Сохранить настройки", false, |s, _| {
                s.sync_settings_edits();
                s.save_config();
            }),
        ]))
        .child(card([
            label("Данные приложения", 15.0, 700.0, p.text),
            col().w_full().gap(4.0).children(paths),
        ]))
        .child(card([
            label("О RadApp", 15.0, 700.0, p.text),
            label(
                format!(
                    "Версия {} · загрузчик русификаторов для игр",
                    env!("CARGO_PKG_VERSION")
                ),
                13.0,
                400.0,
                p.muted,
            ),
            button("about-repository", "Buqet/RadApp на GitHub", false, |_, tx| {
                let _ = tx.open_url("https://github.com/Buqet/RadApp");
            }),
        ]))
}

fn bottom_bar(app: &RadApp) -> El {
    let p = palette();
    let mut children = Vec::new();
    if let Some(task) = &app.task {
        let size = 180.0;
        let fraction = task
            .total
            .filter(|total| *total > 0)
            .map(|total| (task.bytes as f32 / total as f32).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        children.push(
            row()
                .key("task-status")
                .w_full()
                .center_y()
                .justify_between()
                .gap(10.0)
                .child(label(
                    format!("{} · {}", task.label, task.phase),
                    12.0,
                    500.0,
                    p.text,
                ))
                .child(
                    el().key("progress-track")
                        .size(size, 7.0)
                        .radius(4.0)
                        .fill(p.border)
                        .child(
                            el().key("progress-fill")
                                .size(size * fraction, 7.0)
                                .radius(4.0)
                                .fill(p.accent),
                        ),
                )
                .child(label(
                    format!(
                        "{}{}",
                        human_bytes(task.bytes),
                        if task.speed_bps > 0.0 {
                            format!(" · {}/с", human_bytes(task.speed_bps as u64))
                        } else {
                            String::new()
                        }
                    ),
                    11.5,
                    400.0,
                    p.muted,
                )),
        );
    } else if let Some(toast) = &app.toast {
        children.push(
            row()
                .key("toast-status")
                .center_y()
                .gap(7.0)
                .child(label(
                    if toast.error {
                        "Ошибка"
                    } else {
                        "Готово"
                    },
                    12.0,
                    700.0,
                    if toast.error { p.red } else { p.green },
                ))
                .child(label(&toast.text, 12.0, 400.0, p.muted)),
        );
    } else {
        children.push(label("Готово", 12.0, 500.0, p.muted));
    }

    let summary = if let Some(manifest) = &app.manifest {
        format!(
            "{} · {}",
            plural_ru(manifest.games.len(), "игра", "игры", "игр"),
            plural_ru(
                manifest.total_localizations(),
                "русификатор",
                "русификатора",
                "русификаторов"
            )
        )
    } else if app.catalog_error.is_some() {
        "каталог не загружен".to_owned()
    } else {
        String::new()
    };
    let mut summary_children = vec![label(summary, 11.5, 400.0, p.muted)];
    if !app.installed.is_empty() {
        summary_children.push(label(
            format!("Установлено: {}", app.installed.len()),
            11.5,
            600.0,
            p.accent,
        ));
    }

    row()
        .key("radapp-footer")
        .w_full()
        .h(42.0)
        .px(16.0)
        .center_y()
        .justify_between()
        .gap(12.0)
        .fill(p.panel)
        .child(col().grow(1.0).children(children))
        .child(row().center_y().gap(12.0).children(summary_children))
}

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
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}-{}.zip", game.id, loc.id));
    dir.join(name)
}

fn human_bytes(value: u64) -> String {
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

fn plural_ru(n: usize, one: &str, few: &str, many: &str) -> String {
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
