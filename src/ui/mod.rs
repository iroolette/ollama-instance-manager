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
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::{App, Tab};
use crate::monitor::PortState;
use crate::ui::widgets::{
    format_bytes, format_mib, format_percent, format_temperature, panel_block, usage_bar, ACCENT,
    ERROR, MUTED, OK, WARN,
};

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

    let tab_buttons = widgets::draw_tabs(frame, chunks[0], app.active_tab, app.config.language);

    let mut extra_buttons = Vec::new();
    match app.active_tab {
        Tab::System => draw_system(frame, body, app),
        Tab::Profiles => profiles::draw(frame, body, app),
        Tab::Models => models::draw(frame, body, app),
        Tab::Monitor => extra_buttons = monitor::draw(frame, body, app),
    }

    let mut command_buttons = widgets::draw_command_bar(frame, chunks[2], app.active_tab, app.config.language);
    command_buttons.extend(extra_buttons);

    // Модальные окна рисуются последними, поверх вкладок и панели команд.
    profiles::draw_modal(frame, area, app);
    models::draw_modal(frame, area, app);

    UiLayout {
        tab_buttons,
        command_buttons,
    }
}

/// Заголовок раздела на вкладке «Система».
fn section(title: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!("▸ {title}"),
        Style::default()
            .fg(ACCENT)
            .add_modifier(Modifier::BOLD),
    ))
}

/// Строка со значением и отступом.
fn detail(text: impl Into<String>) -> Line<'static> {
    Line::from(format!("  {}", text.into()))
}

/// Вкладка «Система»: диагностика окружения (GPU, RAM, Ollama, порты, диск).
fn draw_system(frame: &mut Frame, area: ratatui::layout::Rect, app: &App) {
    let mut lines: Vec<Line<'static>> = vec![
        Line::from(Span::styled(
            "Диагностика окружения.",
            Style::default().fg(MUTED),
        )),
        Line::from(""),
    ];

    lines.push(section("NVIDIA GPU"));
    if let Some(error) = &app.gpu_error {
        lines.push(Line::from(Span::styled(
            "  NVML недоступен.",
            Style::default().fg(WARN),
        )));
        lines.push(detail(format!("Причина: {error}")));
    } else if app.gpus.is_empty() {
        lines.push(detail("NVIDIA GPU не обнаружены."));
    } else {
        for gpu in &app.gpus {
            let usage = gpu.vram_usage_percent();
            lines.push(Line::from(Span::styled(
                format!("  GPU {}: {}", gpu.index, gpu.name),
                Style::default()
                    .fg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(detail(format!(
                "VRAM [{}] {} / {} ({}%)",
                usage_bar(usage, 20),
                format_mib(gpu.used_vram_mb),
                format_mib(gpu.total_vram_mb),
                usage
            )));
            lines.push(detail(format!(
                "Свободно {} | Загрузка {} | Температура {}",
                format_mib(gpu.free_vram_mb),
                format_percent(gpu.utilization_percent),
                format_temperature(gpu.temperature_c)
            )));
        }
    }
    lines.push(Line::from(""));

    lines.push(section("RAM"));
    if let Some(ram) = &app.system.ram {
        let usage = ram.usage_percent();
        lines.push(detail(format!(
            "Всего {} | Свободно {} | Занято {} ({}%)",
            format_mib(ram.total_mb()),
            format_mib(ram.available_mb()),
            format_mib(ram.used_mb()),
            usage
        )));
        lines.push(detail(format!("[{}] {usage}%", usage_bar(usage, 20))));
    } else if let Some(error) = &app.system.ram_error {
        lines.push(Line::from(Span::styled(
            format!("  Нет данных: {error}"),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(detail("Нет данных."));
    }
    lines.push(Line::from(""));

    lines.push(section("Ollama"));
    let ollama = &app.system.ollama;
    match &ollama.binary_path {
        Some(path) => lines.push(detail(format!("Бинарник: {}", path.display()))),
        None => lines.push(Line::from(Span::styled(
            "  Бинарник: не найден в PATH",
            Style::default().fg(WARN),
        ))),
    }
    match &ollama.version {
        Some(version) => lines.push(detail(format!("Версия: {version}"))),
        None => lines.push(detail("Версия: не определена")),
    }
    if let Some(error) = &ollama.error {
        lines.push(Line::from(Span::styled(
            format!("  Ошибка: {error}"),
            Style::default().fg(ERROR),
        )));
    }
    lines.push(Line::from(""));

    lines.push(section("Порты"));
    if app.system.ports.is_empty() {
        lines.push(detail("Нет данных."));
    } else {
        for port in &app.system.ports {
            let (state, style) = match &port.state {
                PortState::Available => (
                    "свободен".to_string(),
                    Style::default().fg(OK),
                ),
                PortState::Busy => ("занят".to_string(), Style::default().fg(WARN)),
                PortState::Error(err) => (
                    format!("ошибка: {err}"),
                    Style::default().fg(ERROR),
                ),
            };
            lines.push(Line::from(vec![
                Span::raw(format!("  {}:{} — ", app.config.default_host, port.port)),
                Span::styled(state, style),
            ]));
        }
    }
    lines.push(Line::from(""));

    lines.push(section("Диск (OLLAMA_MODELS)"));
    lines.push(detail(format!("Папка: {}", app.config.models_dir.display())));
    if let Some(disk) = &app.system.disk {
        let usage = disk.usage_percent();
        lines.push(detail(format!(
            "Всего {} | Свободно {} | Занято {} ({}%)",
            format_bytes(disk.total_bytes),
            format_bytes(disk.available_bytes),
            format_bytes(disk.used_bytes),
            usage
        )));
        lines.push(detail(format!(
            "[{}] {}% · свободно {} из {}",
            usage_bar(usage, 20),
            usage,
            format_bytes(disk.available_bytes),
            format_bytes(disk.total_bytes)
        )));
    } else if let Some(error) = &app.system.disk_error {
        lines.push(Line::from(Span::styled(
            format!("  Нет данных: {error}"),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(detail("Нет данных."));
    }

    if let Some(message) = &app.status_message {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        )));
    }

    let block = panel_block("Система");
    frame.render_widget(Paragraph::new(lines).block(block), area);
}
