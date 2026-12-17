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
    let mut lines = vec!["Обзор системы.".to_string(), String::new()];

    if let Some(error) = &app.gpu_error {
        lines.push("NVIDIA GPU: NVML недоступен.".to_string());
        lines.push(format!("Причина: {error}"));
    } else if app.gpus.is_empty() {
        lines.push("NVIDIA GPU не обнаружены.".to_string());
    } else {
        lines.push(format!("NVIDIA GPU: обнаружено {}", app.gpus.len()));
        for gpu in &app.gpus {
            let usage = gpu.vram_usage_percent();
            lines.push(format!("GPU {}: {}", gpu.index, gpu.name));
            lines.push(format!(
                "  VRAM [{}] {} / {} МиБ ({}%)",
                vram_bar(usage, 20),
                gpu.used_vram_mb,
                gpu.total_vram_mb,
                usage
            ));
            lines.push(format!(
                "  Свободно {} МиБ | Загрузка {} | Температура {}",
                gpu.free_vram_mb,
                format_percent(gpu.utilization_percent),
                format_temperature(gpu.temperature_c)
            ));
            lines.push(String::new());
        }
    }

    lines.push("RAM: данные не собраны.".to_string());
    lines.push("Ollama: проверка не реализована.".to_string());
    lines.push("Порты: проверка не реализована.".to_string());
    if let Some(message) = &app.status_message {
        lines.push(String::new());
        lines.push(message.clone());
    }
    widgets::draw_placeholder(frame, area, "Система", &lines);
}

/// Текстовая шкала заполнения (0..=100%) шириной `width` символов.
fn vram_bar(percent: u16, width: usize) -> String {
    let percent = percent.min(100);
    let filled = (percent as usize * width) / 100;
    let empty = width.saturating_sub(filled);
    format!("{}{}", "█".repeat(filled), "░".repeat(empty))
}

fn format_percent(value: Option<u32>) -> String {
    value
        .map(|v| format!("{}%", v.min(100)))
        .unwrap_or_else(|| "н/д".to_string())
}

fn format_temperature(value: Option<u32>) -> String {
    value
        .map(|v| format!("{v}°C"))
        .unwrap_or_else(|| "н/д".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vram_bar_handles_bounds_and_midpoint() {
        assert_eq!(vram_bar(0, 10), "░".repeat(10));
        assert_eq!(vram_bar(100, 10), "█".repeat(10));
        assert_eq!(
            vram_bar(50, 10),
            format!("{}{}", "█".repeat(5), "░".repeat(5))
        );
        assert_eq!(vram_bar(150, 10), "█".repeat(10));
    }

    #[test]
    fn optional_metric_formatting_handles_missing_values() {
        assert_eq!(format_percent(None), "н/д");
        assert_eq!(format_percent(Some(42)), "42%");
        assert_eq!(format_percent(Some(120)), "100%");
        assert_eq!(format_temperature(None), "н/д");
        assert_eq!(format_temperature(Some(61)), "61°C");
    }
}
