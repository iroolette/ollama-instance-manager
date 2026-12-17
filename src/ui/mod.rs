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
use crate::monitor::PortState;
use crate::ui::widgets::{format_bytes, format_mib, format_percent, format_temperature, usage_bar};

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
        Tab::Profiles => profiles::draw(frame, body, app),
        Tab::Models => models::draw(frame, body, &app.models, app.pull_progress.as_ref()),
        Tab::Monitor => monitor::draw(
            frame,
            body,
            &app.gpus,
            app.gpu_error.as_deref(),
            &app.system,
            &app.instances,
            &app.logs,
        ),
    }

    let command_buttons = widgets::draw_command_bar(frame, chunks[2], app.active_tab);

    // Модальные окна рисуются последними, поверх вкладок и панели команд.
    profiles::draw_modal(frame, area, app);

    UiLayout {
        tab_buttons,
        command_buttons,
    }
}

/// Вкладка «Система»: диагностика окружения (GPU, RAM, Ollama, порты, диск).
fn draw_system(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let mut lines = vec!["Диагностика окружения.".to_string(), String::new()];

    lines.push("-- NVIDIA GPU --".to_string());
    if let Some(error) = &app.gpu_error {
        lines.push("  NVML недоступен.".to_string());
        lines.push(format!("  Причина: {error}"));
    } else if app.gpus.is_empty() {
        lines.push("  NVIDIA GPU не обнаружены.".to_string());
    } else {
        for gpu in &app.gpus {
            let usage = gpu.vram_usage_percent();
            lines.push(format!("  GPU {}: {}", gpu.index, gpu.name));
            lines.push(format!(
                "    VRAM [{}] {} / {} ({}%)",
                usage_bar(usage, 20),
                format_mib(gpu.used_vram_mb),
                format_mib(gpu.total_vram_mb),
                usage
            ));
            lines.push(format!(
                "    Свободно {} | Загрузка {} | Температура {}",
                format_mib(gpu.free_vram_mb),
                format_percent(gpu.utilization_percent),
                format_temperature(gpu.temperature_c)
            ));
        }
    }
    lines.push(String::new());

    lines.push("-- RAM --".to_string());
    if let Some(ram) = &app.system.ram {
        let usage = ram.usage_percent();
        lines.push(format!(
            "  Всего {} | Свободно {} | Занято {} ({}%)",
            format_mib(ram.total_mb()),
            format_mib(ram.available_mb()),
            format_mib(ram.used_mb()),
            usage
        ));
        lines.push(format!("  [{}]", usage_bar(usage, 20)));
    } else if let Some(error) = &app.system.ram_error {
        lines.push(format!("  Нет данных: {error}"));
    } else {
        lines.push("  Нет данных.".to_string());
    }
    lines.push(String::new());

    lines.push("-- Ollama --".to_string());
    let ollama = &app.system.ollama;
    match &ollama.binary_path {
        Some(path) => lines.push(format!("  Бинарник: {}", path.display())),
        None => lines.push("  Бинарник: не найден в PATH".to_string()),
    }
    match &ollama.version {
        Some(version) => lines.push(format!("  Версия: {version}")),
        None => lines.push("  Версия: не определена".to_string()),
    }
    if let Some(error) = &ollama.error {
        lines.push(format!("  Ошибка: {error}"));
    }
    lines.push(String::new());

    lines.push("-- Порты --".to_string());
    if app.system.ports.is_empty() {
        lines.push("  Нет данных.".to_string());
    } else {
        for port in &app.system.ports {
            let state = match &port.state {
                PortState::Available => "свободен".to_string(),
                PortState::Busy => "занят".to_string(),
                PortState::Error(err) => format!("ошибка: {err}"),
            };
            lines.push(format!(
                "  {}:{} — {state}",
                app.config.default_host, port.port
            ));
        }
    }
    lines.push(String::new());

    lines.push("-- Диск (OLLAMA_MODELS) --".to_string());
    lines.push(format!("  Папка: {}", app.config.models_dir.display()));
    if let Some(disk) = &app.system.disk {
        let usage = disk.usage_percent();
        lines.push(format!(
            "  Всего {} | Свободно {} | Занято {} ({}%)",
            format_bytes(disk.total_bytes),
            format_bytes(disk.available_bytes),
            format_bytes(disk.used_bytes),
            usage
        ));
        lines.push(format!("  [{}]", usage_bar(usage, 20)));
    } else if let Some(error) = &app.system.disk_error {
        lines.push(format!("  Нет данных: {error}"));
    } else {
        lines.push("  Нет данных.".to_string());
    }

    if let Some(message) = &app.status_message {
        lines.push(String::new());
        lines.push(message.clone());
    }
    widgets::draw_placeholder(frame, area, "Система", &lines);
}
