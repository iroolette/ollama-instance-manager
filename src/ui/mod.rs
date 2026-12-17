//! Отрисовка TUI: вкладки, содержимое, нижняя панель команд.
//!
//! Модуль только визуализирует состояние `App` и возвращает `UiLayout`
//! с кликабельными областями; никакой бизнес-логики здесь нет.

pub mod models;
pub mod monitor;
pub mod profiles;
pub mod setup;
pub mod widgets;

pub use widgets::{CommandButton, UiLayout};

use ratatui::layout::{Constraint, Layout};
use ratatui::Frame;

use crate::app::{App, Tab};

/// Отрисовать весь интерфейс и вернуть координаты кликабельных областей.
pub fn draw(frame: &mut Frame, app: &App) -> UiLayout {
    let area = frame.area();
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(area);

    let body = chunks[1];

    let tab_buttons = widgets::draw_tabs(frame, chunks[0], app.active_tab);

    match app.active_tab {
        Tab::System => draw_system(frame, body, app),
        Tab::Profiles => profiles::draw(frame, body, &app.instances),
        Tab::Models => models::draw(frame, body, &app.models, app.pull_progress.as_ref()),
        Tab::Monitor => monitor::draw(frame, body, &app.gpus, &app.instances),
    }

    let command_buttons = widgets::draw_command_bar(frame, chunks[2], app.active_tab);

    UiLayout {
        tab_buttons,
        command_buttons,
    }
}

fn draw_system(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let mut lines = vec![
        "Обзор системы (каркас).".to_string(),
        "GPU, RAM, версия ollama и занятость портов будут добавлены позже.".to_string(),
        String::new(),
        format!("GPU: обнаружено {}", app.gpus.len()),
        "RAM: данные не собраны.".to_string(),
        "Ollama: проверка не реализована.".to_string(),
        "Порты: проверка не реализована.".to_string(),
    ];
    if let Some(message) = &app.status_message {
        lines.push(String::new());
        lines.push(message.clone());
    }
    widgets::draw_placeholder(frame, area, "Система", &lines);
}
