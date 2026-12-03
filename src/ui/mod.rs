//! Интерфейс RadApp на Rune: каталог, карточка игры и настройки.

use crate::app::{RadApp, Toast, View};
use crate::local_games::{LocalGame, LocalLocalization};
use crate::manifest::{ArchiveFormat, CatalogGame, Localization};
use crate::worker::Job;
use rune::{
    col, el, row, text, text_input, Cx, El, ScrollSpec, Spring, SurfaceFit, TextEdit, TextStyle,
    Transition, Tx,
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
    accent_text: rune::Color,
    green: rune::Color,
    yellow: rune::Color,
    red: rune::Color,
}

fn palette(app: &RadApp) -> Palette {
    let color = |value| rune::color::hex(value).expect("valid RadApp palette color");
    let (bg, panel, card, border, text, muted) = match app.config.ui_theme.as_str() {
        "midnight" => (
            "#071018", "#0C1921", "#10232B", "#1D3A3D", "#EFF7F2", "#B3C0BF",
        ),
        "light" => (
            "#F3F6F1", "#FFFFFF", "#FFFFFF", "#D9E2D9", "#17221B", "#526157",
        ),
        _ => (
            "#090D10", "#0E1418", "#141D21", "#25343A", "#F1F5EF", "#B3C0BF",
        ),
    };
    let accent = match app.config.ui_accent.as_str() {
        "lime" => "#C4F36B",
        "ember" => "#F05A46",
        "violet" => "#A884F7",
        "cyan" => "#4CC9F0",
        "mint" => "#51D0A5",
        "amber" => "#F1B94E",
        _ => "#F05A46",
    };
    let accent_text = color(if app.config.ui_theme == "light" {
        match app.config.ui_accent.as_str() {
            "lime" => "#4A6A1C",
            "ember" => "#A9362A",
            "violet" => "#634197",
            "cyan" => "#0D637E",
            "mint" => "#096344",
            "amber" => "#765500",
            _ => "#A9362A",
        }
    } else {
        accent
    });
    Palette {
        bg: color(bg),
        panel: color(panel),
        card: color(card),
        border: color(border),
        text: color(text),
        muted: color(muted),
        accent: color(accent),
        accent_text,
        green: color(if app.config.ui_theme == "light" {
            "#258650"
        } else {
            "#7ED9A0"
        }),
        yellow: color(if app.config.ui_theme == "light" {
            "#9C6A05"
        } else {
            "#F2C365"
        }),
        red: color(if app.config.ui_theme == "light" {
            "#C63838"
        } else {
            "#FF7778"
        }),
    }
}

fn presence_transition(app: &RadApp) -> Transition {
    if app.config.reduce_motion {
        Transition::none()
    } else {
        Transition::scale(0.975)
            .combined(Transition::offset(0.0, 14.0))
            .combined(Transition::opacity())
            .springs(rune::SpringPair::with_exit_ratio(
                rune::Spring::new(0.42, 0.12),
                0.82,
            ))
    }
}

fn style_motion(app: &RadApp) -> Spring {
    if app.config.reduce_motion {
        Spring::NONE
    } else {
        Spring::new(0.34, 0.1)
    }
}

fn label(value: impl Into<String>, size: f32, weight: f32, color: rune::Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(color)
        .wrap()
}

fn card(app: &RadApp, children: impl IntoIterator<Item = El>) -> El {
    let p = palette(app);
    let compact = app.config.compact_ui;
    col()
        .w_full()
        .gap(if compact { 5.0 } else { 9.0 })
        .padding(if compact { 12.0 } else { 18.0 })
        .fill(p.card)
        .radius(if compact { 14.0 } else { 18.0 })
        .border(1.0, p.border.alpha(0.5))
        .hover_fill(p.card.mix(rune::Color::WHITE, 0.045))
        .press_scale(if app.config.reduce_motion { 1.0 } else { 0.992 })
        .continuous_corners()
        .motion(style_motion(app))
        .transition(presence_transition(app))
        .children(children)
}

fn button<F>(app: &RadApp, key: &str, title: &str, primary: bool, action: F) -> El
where
    F: Fn(&mut RadApp, &mut Tx) + 'static,
{
    let p = palette(app);
    let fill = if primary { p.accent } else { p.card };
    let ink = if primary && matches!(app.config.ui_accent.as_str(), "lime" | "amber") {
        color_hex("#23202A")
    } else if primary && matches!(app.config.ui_accent.as_str(), "cyan" | "mint") {
        color_hex("#10212A")
    } else if primary {
        rune::Color::WHITE
    } else {
        p.text
    };
    el().key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .h(if app.config.compact_ui { 36.0 } else { 42.0 })
        .px(if app.config.compact_ui { 14.0 } else { 18.0 })
        .center()
        .radius(14.0)
        .fill(fill)
        .border(
            1.0,
            if primary {
                p.accent.alpha(0.7)
            } else {
                p.border.alpha(0.48)
            },
        )
        .hover_fill(fill.mix(rune::Color::WHITE, if primary { 0.16 } else { 0.09 }))
        .press_fill(fill.mix(rune::Color::BLACK, 0.17))
        .hover_border(p.accent.alpha(0.72))
        .press_scale(if app.config.reduce_motion { 1.0 } else { 0.965 })
        .press_offset(0.0, 1.0)
        .motion(style_motion(app))
        .transition(presence_transition(app))
        .on_press_tx(action)
        .child(label(title.to_owned(), 13.5, 600.0, ink).a11y_hidden())
}

fn color_hex(value: &str) -> rune::Color {
    rune::color::hex(value).expect("valid RadApp color")
}

pub fn view(app: &RadApp, _cx: &mut Cx<RadApp>) -> El {
    let p = palette(app);
    let page_key = match &app.view {
        View::Catalog => "catalog".to_owned(),
        View::Game(id) => format!("game-{id}"),
        View::LocalGame(id) => format!("local-game-{id}"),
        View::Settings => "settings".to_owned(),
    };
    row()
        .key("radapp-root")
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(sidebar(app))
        .child(
            col()
                .key("workspace")
                .grow(1.0)
                .h_full()
                .fill(p.bg)
                .child(top_bar(app))
                .child(
                    col()
                        .key("radapp-content")
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec::default())
                        .padding(if app.config.compact_ui { 16.0 } else { 24.0 })
                        .gap(if app.config.compact_ui { 10.0 } else { 16.0 })
                        .fill(p.bg)
                        .child(
                            col()
                                .key(format!("page-{page_key}"))
                                .w_full()
                                .transition(presence_transition(app))
                                .child(match app.view.clone() {
                                    View::Catalog => catalog_view(app),
                                    View::Game(id) => game_view(app, &id),
                                    View::LocalGame(id) => local_game_view(app, &id),
                                    View::Settings => settings_view(app),
                                }),
                        ),
                )
                .child(bottom_bar(app)),
        )
}

fn nav_entry<F>(app: &RadApp, key: &str, marker: &str, title: &str, active: bool, action: F) -> El
where
    F: Fn(&mut RadApp, &mut Tx) + 'static,
{
    let p = palette(app);
    let active_fill = p.accent.alpha(0.12);
    row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .w_full()
        .h(45.0)
        .px(9.0)
        .center_y()
        .gap(10.0)
        .radius(12.0)
        .fill(if active { active_fill } else { p.panel })
        .border(
            1.0,
            if active {
                p.accent.alpha(0.17)
            } else {
                p.panel
            },
        )
        .hover_fill(if active {
            p.accent.alpha(0.17)
        } else {
            p.card.mix(rune::Color::WHITE, 0.055)
        })
        .press_scale(if app.config.reduce_motion { 1.0 } else { 0.98 })
        .press_offset(0.0, 1.0)
        .motion(style_motion(app))
        .transition(presence_transition(app))
        .on_press_tx(action)
        .child(
            el().size(27.0, 27.0)
                .center()
                .radius(8.0)
                .fill(if active { p.accent } else { p.card })
                .child(label(
                    marker,
                    9.5,
                    800.0,
                    if active && matches!(app.config.ui_accent.as_str(), "lime" | "amber") {
                        color_hex("#18200F")
                    } else if active {
                        rune::Color::BLACK
                    } else {
                        p.muted
                    },
                )),
        )
        .child(label(
            title,
            13.0,
            if active { 700.0 } else { 550.0 },
            if active { p.text } else { p.muted },
        ))
}

fn sidebar(app: &RadApp) -> El {
    let p = palette(app);
    let settings = app.view == View::Settings;
    let status = if app.task.is_some() {
        ("В ПРОЦЕССЕ", p.accent)
    } else if app.catalog_error.is_some() {
        ("НУЖНО ОБНОВИТЬ", p.yellow)
    } else {
        ("РАБОЧЕЕ СОСТОЯНИЕ", p.green)
    };
    let remote_count = app
        .manifest
        .as_ref()
        .map_or(0, |manifest| manifest.games.len());
    let embedded_only = app
        .local_games
        .iter()
        .filter(|game| {
            app.manifest
                .as_ref()
                .is_none_or(|manifest| manifest.game(&game.id).is_none())
        })
        .count();
    let game_count = if app.manifest.is_some() {
        remote_count + embedded_only
    } else {
        app.local_games.len()
    }
    .to_string();
    let installed_count = app.installed.len().to_string();

    col()
        .key("radapp-sidebar")
        .w(218.0)
        .h_full()
        .padding(16.0)
        .gap(15.0)
        .fill(p.panel)
        .child(brand_logo(app))
        .child(
            col()
                .gap(3.0)
                .child(label("ЛОКАЛИЗАЦИИ ДЛЯ ИГР", 9.5, 800.0, p.accent_text))
                .child(label("Библиотека переводов", 11.5, 500.0, p.muted)),
        )
        .child(el().w_full().h(1.0).fill(p.border))
        .child(label("РАБОЧИЙ СТОЛ", 9.0, 800.0, p.muted))
        .child(nav_entry(
            app,
            "nav-catalog",
            "01",
            "Каталог игр",
            !settings,
            |state, _| state.view = View::Catalog,
        ))
        .child(nav_entry(
            app,
            "nav-settings",
            "02",
            "Настройки",
            settings,
            |state, _| state.view = View::Settings,
        ))
        .child(el().grow(1.0))
        .child(
            col()
                .w_full()
                .gap(12.0)
                .padding(13.0)
                .radius(15.0)
                .fill(p.card)
                .border(1.0, p.border.alpha(0.32))
                .child(label("МОЯ БИБЛИОТЕКА", 9.0, 800.0, p.muted))
                .child(row().w_full().justify_between().children([
                    col().gap(2.0).children([
                        label(game_count, 23.0, 800.0, p.text),
                        label("ИГРЫ", 9.0, 800.0, p.muted),
                    ]),
                    col().gap(2.0).children([
                        label(installed_count, 23.0, 800.0, p.accent_text),
                        label("УСТАНОВЛЕНО", 9.0, 800.0, p.muted),
                    ]),
                ]))
                .child(
                    row()
                        .center_y()
                        .gap(7.0)
                        .child(el().size(7.0, 7.0).radius(4.0).fill(status.1))
                        .child(label(status.0, 9.0, 800.0, status.1)),
                ),
        )
        .child(
            col()
                .gap(4.0)
                .child(label("ЗАЩИЩЁННАЯ УСТАНОВКА", 9.0, 800.0, p.muted))
                .child(label("HTTPS   ·   SHA-256   ·   ОТКАТ", 9.5, 700.0, p.text)),
        )
}

fn brand_logo(app: &RadApp) -> El {
    if let Some(image) = &app.logo_image {
        let logo = el().key("radapp-logo-image").size(128.0, 44.0).radius(7.0);
        let logo = if app.config.ui_theme == "light" {
            logo.fill(color_hex("#17151B"))
        } else {
            logo
        };
        return logo.pixels_fit(image.pixels(), SurfaceFit::Fit);
    }
    let p = palette(app);
    row()
        .gap(0.0)
        .child(label("RAD", 21.0, 800.0, p.accent_text))
        .child(label("APP", 21.0, 800.0, p.text))
}

fn top_bar(app: &RadApp) -> El {
    let p = palette(app);
    let settings = app.view == View::Settings;
    let (eyebrow, title) = if settings {
        (
            "СИСТЕМА   /   ПЕРСОНАЛИЗАЦИЯ",
            "Настрой рабочее пространство",
        )
    } else {
        ("RADAPP   /   БИБЛИОТЕКА ИГР", "Твоя игровая библиотека")
    };
    let search = text_input(&app.search_edit, TextStyle::new(14.0, 400.0))
        .key("search")
        .label("Поиск игр")
        .single_line()
        .w(216.0)
        .h(38.0)
        .padding(10.0)
        .radius(11.0)
        .fill(p.panel)
        .color(p.text)
        .border(1.0, p.border)
        .placeholder("Поиск игры…", p.muted)
        .on_edit(|s: &mut RadApp| &mut s.search_edit);

    let mut actions = row().center_y().gap(8.0);
    if !settings {
        actions = actions.child(search);
    }
    actions = actions.child(button(
        app,
        "toggle-settings",
        if settings {
            "Назад в каталог"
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
    ));

    row()
        .key("radapp-header")
        .w_full()
        .h(74.0)
        .px(26.0)
        .center_y()
        .justify_between()
        .fill(p.bg)
        .child(
            col()
                .gap(3.0)
                .child(label(eyebrow, 8.5, 800.0, p.accent_text))
                .child(label(title, 16.0, 700.0, p.text)),
        )
        .child(actions)
}

fn catalog_hero(app: &RadApp) -> El {
    let p = palette(app);
    let has_games = app
        .manifest
        .as_ref()
        .is_some_and(|manifest| !manifest.games.is_empty())
        || !app.local_games.is_empty();
    let hero_height = if has_games { 112.0 } else { 188.0 };
    let art = if let Some(image) = &app.hero_image {
        el().key("hero-key-art")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pixels_fit(image.pixels(), SurfaceFit::Fill)
            .clip_rounded(22.0)
    } else {
        el().key("hero-key-art-fallback")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .gradient(p.accent.mix(p.panel, 0.2), p.panel)
            .child(label("RU", 54.0, 900.0, p.accent_text))
    };

    row()
        .key("catalog-hero")
        .w_full()
        .h(hero_height)
        .fill(p.card)
        .radius(22.0)
        .border(1.0, p.border.alpha(0.45))
        .shadow(7.0, 22.0, rune::Color::BLACK.alpha(0.24))
        .clip_rounded(22.0)
        .hover_fill(p.card.mix(p.accent, 0.055))
        .motion(style_motion(app))
        .transition(presence_transition(app))
        .child(art)
        .child(
            el().key("hero-photo-scrim")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radial_gradient(
                    [0.20, 0.52],
                    475.0,
                    [
                        (0.0, p.bg.alpha(0.88)),
                        (0.60, p.bg.alpha(0.72)),
                        (1.0, p.bg.alpha(0.03)),
                    ],
                ),
        )
        .child(if has_games {
            let syncing = app
                .task
                .as_ref()
                .is_some_and(|task| task.label == "Загрузка каталога");
            col()
                .key("catalog-hero-copy")
                .grow(1.0)
                .h_full()
                .justify_between()
                .padding(16.0)
                .child(
                    row()
                        .center_y()
                        .gap(7.0)
                        .child(el().size(7.0, 7.0).radius(4.0).fill(p.accent))
                        .child(label("БИБЛИОТЕКА ПЕРЕВОДОВ", 9.5, 800.0, p.accent_text)),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .justify_between()
                        .gap(12.0)
                        .child(label("Играй на своём языке.", 25.0, 850.0, p.text))
                        .child(button(
                            app,
                            "hero-refresh-catalog",
                            if syncing {
                                "Синхронизируем…"
                            } else {
                                "Синхронизировать"
                            },
                            !syncing,
                            |state, _| state.refresh_catalog(),
                        )),
                )
        } else {
            col()
                .key("catalog-hero-copy")
                .grow(1.0)
                .h_full()
                .justify_between()
                .padding(20.0)
                .child(
                    row()
                        .center_y()
                        .gap(7.0)
                        .child(el().size(7.0, 7.0).radius(4.0).fill(p.accent))
                        .child(label(
                            "ИГРАЙ БЕЗ ЯЗЫКОВЫХ БАРЬЕРОВ",
                            10.0,
                            800.0,
                            p.accent_text,
                        )),
                )
                .child(label("Играй.\nНа своём языке.", 31.0, 850.0, p.text))
                .child(label(
                    "Игровая библиотека без языковых барьеров.",
                    13.0,
                    450.0,
                    p.muted,
                ))
                .child(button(
                    app,
                    "hero-refresh-catalog",
                    if app
                        .task
                        .as_ref()
                        .is_some_and(|task| task.label == "Загрузка каталога")
                    {
                        "Синхронизируем…"
                    } else {
                        "Синхронизировать"
                    },
                    !app.task
                        .as_ref()
                        .is_some_and(|task| task.label == "Загрузка каталога"),
                    |state, _| state.refresh_catalog(),
                ))
                .child(label(
                    "HTTPS   ·   SHA-256   ·   БЭКАП ПЕРЕД ЗАПИСЬЮ",
                    9.5,
                    800.0,
                    p.muted,
                ))
        })
}

fn catalog_view(app: &RadApp) -> El {
    let p = palette(app);
    let mut local_sections = Vec::new();
    if !app.local_games.is_empty() {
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
            local_sections.push(card(
                app,
                [label(
                    "Встроенные игры не найдены по запросу.",
                    13.0,
                    400.0,
                    p.muted,
                )],
            ));
        } else {
            local_sections.push(
                col()
                    .key("embedded-games")
                    .w_full()
                    .gap(9.0)
                    .children(games.into_iter().map(|game| local_game_card(app, game))),
            );
        }
    }
    if !app.local_game_warnings.is_empty() {
        local_sections.push(card(
            app,
            std::iter::once(label(
                "Некоторые пакеты Games не прошли проверку",
                14.0,
                700.0,
                p.yellow,
            ))
            .chain(
                app.local_game_warnings
                    .iter()
                    .take(4)
                    .cloned()
                    .map(|warning| label(warning, 12.0, 400.0, p.muted)),
            ),
        ));
    }

    col()
        .key("catalog-dashboard")
        .w_full()
        .gap(15.0)
        .child(catalog_hero(app))
        .child(
            row()
                .key("catalog-columns")
                .w_full()
                .gap(14.0)
                .child(
                    col()
                        .key("library-column")
                        .grow(1.0)
                        .gap(11.0)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .justify_between()
                                .child(col().gap(2.0).children([
                                    label("Игровая библиотека", 19.0, 800.0, p.text),
                                    label("Переводы, готовые к установке", 12.5, 400.0, p.muted),
                                ]))
                                .child(label("КАТАЛОГ ИГР", 10.5, 800.0, p.accent_text)),
                        )
                        .children(local_sections)
                        .child(remote_catalog_view(app)),
                )
                .child(catalog_rail(app)),
        )
}

fn catalog_rail(app: &RadApp) -> El {
    let p = palette(app);
    col().key("catalog-side-notes").w(214.0).gap(12.0).child(
        col()
            .w_full()
            .gap(9.0)
            .padding(13.0)
            .radius(16.0)
            .fill(p.panel)
            .border(1.0, p.border.alpha(0.38))
            .child(label("БЕЗОПАСНАЯ УСТАНОВКА", 9.5, 800.0, p.accent_text))
            .child(label(
                "Чистая установка.\nПолный контроль.",
                16.0,
                750.0,
                p.text,
            ))
            .child(label(
                "Проверенные файлы и безопасный откат. Без скриптов.",
                10.5,
                400.0,
                p.muted,
            ))
            .child(el().w_full().h(1.0).fill(p.border))
            .child(label("01   HTTPS-ИСТОЧНИК", 9.0, 800.0, p.text))
            .child(label("02   SHA-256", 9.0, 800.0, p.text))
            .child(label("03   БЭКАП + ОТКАТ", 9.0, 800.0, p.text)),
    )
}

fn local_game_card(app: &RadApp, game: &LocalGame) -> El {
    let p = palette(app);
    let id = game.id.clone();
    let installed = app.installed_for(&game.id);
    let installed_version = installed.map(|record| record.version.clone());
    let update_available = installed.is_some_and(|record| {
        game.localizations.iter().any(|localization| {
            localization.id == record.loc_id && localization.version != record.version
        })
    });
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
    if update_available {
        let old_version = installed_version.as_deref().unwrap_or("?");
        let latest = game
            .localizations
            .iter()
            .find(|localization| {
                installed.is_some_and(|record| {
                    localization.id == record.loc_id && localization.version != record.version
                })
            })
            .map(|localization| localization.version.as_str())
            .unwrap_or("?");
        details.push(label(
            format!("Обновление · v{old_version} → v{latest}"),
            12.5,
            700.0,
            p.yellow,
        ));
    } else if let Some(version) = installed_version.as_deref() {
        details.push(label(
            format!("Установлено · v{version}"),
            12.5,
            600.0,
            p.green,
        ));
    } else {
        details.push(label("Не установлено", 12.5, 600.0, p.muted));
    }
    let action_label = if update_available {
        "Обновить"
    } else if installed.is_some() {
        "Управление"
    } else {
        "Выбрать перевод"
    };
    card(
        app,
        [row()
            .key(format!("embedded-game-row-{}", game.id))
            .w_full()
            .center_y()
            .gap(12.0)
            .child(cover_thumb(app, &game.id, 76.0, 104.0))
            .child(col().grow(1.0).gap(4.0).children(details))
            .child(button(
                app,
                &format!("open-local-game-{}", game.id),
                action_label,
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
            ))],
    )
}

fn cover_thumb(app: &RadApp, game_id: &str, width: f32, height: f32) -> El {
    let p = palette(app);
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
    let p = palette(app);
    if app.manifest.is_none() {
        if let Some(error) = &app.catalog_error {
            let error = error.clone();
            return card(
                app,
                [
                    label("Не удалось загрузить каталог", 18.0, 700.0, p.red),
                    label(error, 13.0, 400.0, p.muted),
                    button(app, "retry-catalog", "Повторить", true, |s, _| {
                        s.refresh_catalog()
                    }),
                ],
            );
        }
        return card(
            app,
            [
                label("Загрузка каталога…", 17.0, 600.0, p.text),
                label(
                    "Подключаемся к каталогу русификаторов.",
                    13.0,
                    400.0,
                    p.muted,
                ),
            ],
        );
    }

    let Some(manifest) = &app.manifest else {
        return col();
    };
    if manifest.games.is_empty() {
        return card(
            app,
            [
                label("Пока нет игр", 18.0, 700.0, p.text),
                label(
                    "Нажмите «Синхронизировать» в баннере, чтобы загрузить каталог.",
                    14.0,
                    400.0,
                    p.muted,
                ),
            ],
        );
    }

    let games = manifest.search(app.search_edit.text.trim());
    if games.is_empty() {
        return card(
            app,
            [label("По запросу ничего не найдено", 14.0, 500.0, p.muted)],
        );
    }

    col()
        .key("game-catalog")
        .w_full()
        .gap(8.0)
        .children(games.into_iter().map(|game| {
            let game_id = game.id.clone();
            let installed = app.installed_for(&game.id);
            let installed_record = installed.cloned();
            let update_version = installed.and_then(|record| {
                game.localizations
                    .iter()
                    .find(|localization| {
                        localization.id == record.loc_id && localization.version != record.version
                    })
                    .map(|localization| localization.version.clone())
            });
            let update_available = update_version.is_some();
            let compatible_versions = game
                .localizations
                .iter()
                .filter_map(|localization| localization.game_version.as_deref())
                .map(str::to_owned)
                .collect::<BTreeSet<_>>();
            let mut details = vec![
                label(&game.title, 17.0, 700.0, p.text),
                label(
                    game.note
                        .clone()
                        .or_else(|| game.publisher.clone())
                        .unwrap_or_else(|| "Перевод для игры".to_owned()),
                    12.5,
                    400.0,
                    p.muted,
                ),
                label(
                    plural_ru(
                        game.localizations.len(),
                        "вариант перевода",
                        "варианта перевода",
                        "вариантов перевода",
                    ),
                    12.5,
                    400.0,
                    p.muted,
                ),
            ];
            if !compatible_versions.is_empty() {
                let versions = compatible_versions
                    .iter()
                    .map(|version| format!("v{version}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                details.push(label(
                    format!("Совместимость: {versions}"),
                    12.5,
                    500.0,
                    p.accent_text,
                ));
            }
            if let Some(version) = update_version {
                let old_version = installed_record
                    .as_ref()
                    .map(|record| record.version.as_str())
                    .unwrap_or("?");
                details.push(label(
                    format!("Обновление · v{old_version} → v{version}"),
                    12.5,
                    700.0,
                    p.yellow,
                ));
            } else if let Some(record) = installed_record.as_ref() {
                details.push(label(
                    format!("Установлено · v{}", record.version),
                    12.5,
                    600.0,
                    p.green,
                ));
            } else {
                details.push(label("Не установлено", 12.5, 600.0, p.muted));
            }
            let action_label = if update_available {
                "Обновить"
            } else if installed_record.is_some() {
                "Управление"
            } else {
                "Выбрать перевод"
            };
            card(
                app,
                [row()
                    .key(format!("game-row-{}", game.id))
                    .w_full()
                    .center_y()
                    .gap(12.0)
                    .child(game_cover(app, game))
                    .child(col().grow(1.0).gap(4.0).children(details))
                    .child(button(
                        app,
                        &format!("open-game-{}", game.id),
                        action_label,
                        true,
                        move |s, _| {
                            if let Some(game) =
                                s.manifest.as_ref().and_then(|m| m.game(&game_id)).cloned()
                            {
                                s.open_game(&game);
                            }
                        },
                    ))],
            )
        }))
}

fn game_mark(app: &RadApp, title: &str) -> El {
    let p = palette(app);
    let initials = title
        .split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect::<String>();
    el().size(54.0, 66.0)
        .center()
        .radius(12.0)
        .gradient(p.accent.mix(p.panel, 0.62), p.panel)
        .border(1.0, p.accent.alpha(0.2))
        .child(label(initials, 17.0, 850.0, p.accent_text))
}

fn game_cover(app: &RadApp, game: &CatalogGame) -> El {
    if let Some(image) = app.remote_cover_images.get(&game.id) {
        el().key(format!("remote-cover-{}", game.id))
            .size(54.0, 66.0)
            .radius(12.0)
            .pixels_fit(image.pixels(), SurfaceFit::Fill)
            .clip_rounded(12.0)
    } else {
        game_mark(app, &game.title)
    }
}

fn local_game_view(app: &RadApp, game_id: &str) -> El {
    let p = palette(app);
    let Some(game) = app
        .local_games
        .iter()
        .find(|candidate| candidate.id == game_id)
        .cloned()
    else {
        return card(
            app,
            [
                label("Встроенный пакет не найден.", 14.0, 500.0, p.muted),
                button(
                    app,
                    "back-to-catalog",
                    "← Каталог",
                    false,
                    |state, _| state.view = View::Catalog,
                ),
            ],
        );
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
            app,
            "back-to-catalog",
            "← Каталог",
            false,
            |state, _| state.view = View::Catalog,
        ),
        card(
            app,
            [row()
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
                            p.accent_text,
                        ))
                        .child(label(
                            format!("Доступно локализаций: {}", game.localizations.len()),
                            12.5,
                            400.0,
                            p.muted,
                        )),
                )],
        ),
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
    let p = palette(app);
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
        .color(p.text)
        .border(1.0, p.border)
        .placeholder("Например: D:\\Games\\Slime Rancher", p.muted)
        .on_edit(|state: &mut RadApp| &mut state.path_edit);
    let mut actions = Vec::new();
    if game.steam_appid.is_some() {
        let game_for_steam = game.clone();
        actions.push(button(
            app,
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
            app,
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
        app,
        "save-game-folder",
        "Сохранить путь",
        true,
        move |state, _| state.save_game_path(&game_id),
    ));
    card(
        app,
        [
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
        ],
    )
}

fn local_localization_card(
    app: &RadApp,
    game: &LocalGame,
    loc: &LocalLocalization,
    have_dir: bool,
) -> El {
    let p = palette(app);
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
            p.accent_text,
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
                app,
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
                app,
                &format!("cancel-uninstall-{key}"),
                "Отмена",
                false,
                |state, _| state.confirm_uninstall = None,
            ));
        } else {
            let game_id = game.id.clone();
            let loc_id = loc.id.clone();
            actions.push(button(
                app,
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
    actions.push(button(app,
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
    card(app, rows).key(format!("localization-{key}"))
}

fn game_view(app: &RadApp, game_id: &str) -> El {
    let p = palette(app);
    let Some(game) = app.manifest.as_ref().and_then(|m| m.game(game_id)).cloned() else {
        return card(
            app,
            [
                label("Игра больше не найдена в каталоге.", 14.0, 500.0, p.muted),
                button(
                    app,
                    "back-to-catalog",
                    "← Каталог",
                    false,
                    |s, _| s.view = View::Catalog,
                ),
            ],
        );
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
        button(
            app,
            "back-to-catalog",
            "← Каталог",
            false,
            |s, _| s.view = View::Catalog,
        ),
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
        sections.push(card(
            app,
            [label(
                "Для этой игры пока нет русификаторов.",
                13.0,
                400.0,
                p.muted,
            )],
        ));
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
    let p = palette(app);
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
        .color(p.text)
        .border(1.0, p.border)
        .placeholder("Например: D:\\Games\\Slime Rancher", p.muted)
        .on_edit(|s: &mut RadApp| &mut s.path_edit);

    let mut actions = Vec::new();
    if game.steam_appid.is_some() {
        actions.push(button(
            app,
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
            app,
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
        app,
        "save-game-folder",
        "Сохранить путь",
        true,
        move |s, _| s.save_game_path(&game_id),
    ));

    card(
        app,
        [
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
        ],
    )
}

fn localization_card(app: &RadApp, game: &CatalogGame, loc: &Localization, have_dir: bool) -> El {
    let p = palette(app);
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
        .child(label(
            format!("v{}", loc.version),
            15.0,
            700.0,
            p.accent_text,
        ))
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
    if let Some(game_version) = loc.game_version.as_deref() {
        metadata.push(label(
            format!("Совместимость: v{game_version}"),
            12.0,
            500.0,
            p.accent_text,
        ));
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
                app,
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
                app,
                &format!("cancel-uninstall-{key_prefix}"),
                "Отмена",
                false,
                |s, _| s.confirm_uninstall = None,
            ));
        } else {
            let gid = game.id.clone();
            let lid = loc.id.clone();
            actions.push(button(
                app,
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
        app,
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
        app,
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
    card(app, rows).key(format!("localization-{key_prefix}"))
}

fn theme_choice(app: &RadApp, id: &'static str, title: &'static str) -> El {
    let selected = app.config.ui_theme == id;
    let caption = if selected {
        format!("✓ {title}")
    } else {
        title.to_owned()
    };
    let next = id.to_owned();
    button(
        app,
        &format!("theme-{id}"),
        &caption,
        selected,
        move |state, _| {
            state.config.ui_theme = next.clone();
            state.save_config();
        },
    )
}

fn accent_choice(app: &RadApp, id: &'static str, title: &'static str) -> El {
    let p = palette(app);
    let selected = app.config.ui_accent == id;
    let fill = color_hex(match id {
        "lime" => "#C4F36B",
        "violet" => "#A884F7",
        "cyan" => "#4CC9F0",
        "mint" => "#51D0A5",
        "amber" => "#F1B94E",
        _ => "#F05A46",
    });
    let next = id.to_owned();
    row()
        .key(format!("accent-{id}"))
        .role("button")
        .label(format!("Акцентный цвет: {title}"))
        .focusable(true)
        .center_y()
        .gap(7.0)
        .h(36.0)
        .px(10.0)
        .radius(18.0)
        .fill(if selected { p.panel } else { p.card })
        .border(
            if selected { 2.0 } else { 1.0 },
            if selected { p.accent_text } else { p.border },
        )
        .hover_fill(p.panel)
        .hover_border(p.accent_text)
        .press_scale(if app.config.reduce_motion { 1.0 } else { 0.97 })
        .motion(style_motion(app))
        .on_press_tx(move |state: &mut RadApp, _| {
            state.config.ui_accent = next.clone();
            state.save_config();
        })
        .child(el().size(14.0, 14.0).radius(7.0).fill(fill))
        .child(label(title, 12.0, 600.0, p.text))
        .child(if selected {
            label("✓", 12.0, 800.0, p.accent_text)
        } else {
            el()
        })
}

fn appearance_card(app: &RadApp) -> El {
    let p = palette(app);
    card(
        app,
        [
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(col().gap(3.0).children([
                    label("Внешний вид", 17.0, 750.0, p.text),
                    label(
                        "Изменения сохраняются сразу на этом компьютере.",
                        12.0,
                        400.0,
                        p.muted,
                    ),
                ]))
                .child(label(
                    if app.config.reduce_motion {
                        "Анимации сокращены"
                    } else {
                        "Плавные переходы включены"
                    },
                    11.0,
                    600.0,
                    p.accent_text,
                )),
            label("ТЕМА", 10.0, 800.0, p.muted),
            row().w_full().gap(8.0).children([
                theme_choice(app, "dark", "Обсидиан"),
                theme_choice(app, "midnight", "Полночь"),
                theme_choice(app, "light", "Светлая"),
            ]),
            label("АКЦЕНТНЫЙ ЦВЕТ", 10.0, 800.0, p.muted),
            row().w_full().gap(8.0).children([
                accent_choice(app, "lime", "Лайм"),
                accent_choice(app, "ember", "Коралл"),
                accent_choice(app, "violet", "Ирис"),
                accent_choice(app, "cyan", "Лазурь"),
                accent_choice(app, "mint", "Мята"),
                accent_choice(app, "amber", "Янтарь"),
            ]),
            label("ПЛОТНОСТЬ И АНИМАЦИИ", 10.0, 800.0, p.muted),
            row()
                .w_full()
                .gap(8.0)
                .child(button(
                    app,
                    "density-comfortable",
                    if app.config.compact_ui {
                        "Просторный"
                    } else {
                        "✓ Просторный"
                    },
                    !app.config.compact_ui,
                    |state, _| {
                        state.config.compact_ui = false;
                        state.save_config();
                    },
                ))
                .child(button(
                    app,
                    "density-compact",
                    if app.config.compact_ui {
                        "✓ Компактный"
                    } else {
                        "Компактный"
                    },
                    app.config.compact_ui,
                    |state, _| {
                        state.config.compact_ui = true;
                        state.save_config();
                    },
                ))
                .child(button(
                    app,
                    "toggle-reduced-motion",
                    if app.config.reduce_motion {
                        "Включить анимации"
                    } else {
                        "Уменьшить анимации"
                    },
                    false,
                    |state, _| {
                        state.config.reduce_motion = !state.config.reduce_motion;
                        state.save_config();
                    },
                )),
        ],
    )
}

fn settings_view(app: &RadApp) -> El {
    let p = palette(app);
    let catalog_input = text_input(&app.catalog_url_edit, TextStyle::new(13.0, 400.0))
        .key("catalog-url")
        .label("URL каталога")
        .single_line()
        .w_full()
        .h(38.0)
        .padding(8.0)
        .radius(7.0)
        .fill(p.bg)
        .color(p.text)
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
        .color(p.text)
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
        app,
        "open-project-repository",
        "Открыть GitHub RadApp",
        false,
        |_, tx| {
            let _ = tx.open_url("https://github.com/Buqet/RadApp");
        },
    ));
    col()
        .w_full()
        .gap(if app.config.compact_ui { 8.0 } else { 12.0 })
        .child(label("Настройки", 24.0, 750.0, p.text))
        .child(appearance_card(app))
        .child(card(app, [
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
                .child(button(app,
                    "save-settings",
                    "Сохранить и обновить",
                    true,
                    |s, _| {
                        s.sync_settings_edits();
                        s.save_config();
                        s.refresh_catalog();
                    },
                ))
                .child(button(app, "reset-catalog", "Сбросить URL", false, |s, _| {
                    s.catalog_url_edit = TextEdit::new(crate::paths::DEFAULT_CATALOG_URL);
                    s.config.catalog_url = crate::paths::DEFAULT_CATALOG_URL.to_owned();
                    s.save_config();
                    s.refresh_catalog();
                })),
        ]))
        .child(card(app, [
            label("Steam", 15.0, 700.0, p.text),
            label(
                "Необязательный путь к папке Steam. Если поле пустое, RadApp проверит стандартные пути и библиотеки Steam.",
                12.5,
                400.0,
                p.muted,
            ),
            steam_input,
            button(app, "save-steam-path", "Сохранить настройки", false, |s, _| {
                s.sync_settings_edits();
                s.save_config();
            }),
        ]))
        .child(card(app, [
            label("Данные приложения", 15.0, 700.0, p.text),
            col().w_full().gap(4.0).children(paths),
        ]))
        .child(card(app, [
            label("Для авторов переводов", 15.0, 700.0, p.text),
            label(
                "Свой пакет можно добавить в Games/ и встроить в сборку RadApp. Это раздел для авторов, а не обычная установка переводов.",
                12.5,
                400.0,
                p.muted,
            ),
            button(
                app,
                "open-games-guide",
                "Инструкция по пакетам Games",
                false,
                |_, tx| {
                    let _ = tx.open_url("https://github.com/Buqet/RadApp/tree/main/Games");
                },
            ),
        ]))
        .child(card(app, [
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
            button(app, "about-repository", "Buqet/RadApp на GitHub", false, |_, tx| {
                let _ = tx.open_url("https://github.com/Buqet/RadApp");
            }),
        ]))
}

fn bottom_bar(app: &RadApp) -> El {
    let p = palette(app);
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
                    12.5,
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
        children.push(label("●  СИСТЕМА ГОТОВА", 11.0, 800.0, p.green));
    }

    let summary = if let Some(manifest) = &app.manifest {
        if manifest.games.is_empty()
            && app
                .toast
                .as_ref()
                .is_some_and(|toast| !toast.error && toast.text == "Каталог пуст")
        {
            String::new()
        } else if manifest.games.is_empty() {
            "Каталог пуст".to_owned()
        } else {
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
        }
    } else if app.catalog_error.is_some() {
        "каталог не загружен".to_owned()
    } else {
        String::new()
    };
    let summary_children = vec![label(summary, 12.5, 500.0, p.muted)];

    row()
        .key("radapp-footer")
        .w_full()
        .h(46.0)
        .px(22.0)
        .center_y()
        .justify_between()
        .gap(12.0)
        .fill(p.panel)
        .border(1.0, p.border.alpha(0.34))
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
