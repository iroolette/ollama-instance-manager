//! Отрисовка TUI: вкладки, содержимое, нижняя панель команд.
//!
//! Модуль только визуализирует состояние `App` и возвращает `UiLayout`
//! с кликабельными областями; никакой бизнес-логики здесь нет.

pub mod models;
pub mod monitor;
pub mod profiles;
pub mod setup;
pub mod theme;
pub mod widgets;

pub use widgets::{CommandButton, UiLayout};

use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::{App, Tab};
use crate::i18n::Dict;
use crate::monitor::PortState;
use crate::ui::theme::{
    active_panel_block, ACCENT, ERROR, MUTED, OK, TEXT, WARN,
};
use crate::ui::widgets::{
    format_bytes, format_mib, format_percent, format_temperature, styled_usage_line, usage_bar,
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

    let (tab_buttons, language_rect) =
        widgets::draw_tabs_with_language(frame, chunks[0], app.active_tab, app.config.language);

    let mut extra_buttons = Vec::new();
    let mut profile_table = None;
    let mut models_table = None;
    let mut monitor_table = None;
    match app.active_tab {
        Tab::System => draw_system(frame, body, app),
        Tab::Profiles => profile_table = profiles::draw(frame, body, app),
        Tab::Models => models_table = models::draw(frame, body, app),
        Tab::Monitor => {
            let (buttons, rows) = monitor::draw(frame, body, app);
            extra_buttons = buttons;
            monitor_table = rows;
        }
    }

    let mut command_buttons =
        widgets::draw_command_bar(frame, chunks[2], app.active_tab, app.config.language);
    command_buttons.extend(extra_buttons);
    command_buttons.push((widgets::CommandButton::ToggleLanguage, language_rect));

    // Модальные окна рисуются последними, поверх вкладок и панели команд.
    if app.profile_modal.is_some() || app.model_modal.is_some() {
        widgets::dim_background(frame, area);
    }
    profiles::draw_modal(frame, area, app);
    models::draw_modal(frame, area, app);

    UiLayout {
        tab_buttons,
        command_buttons,
        profile_table,
        models_table,
        monitor_table,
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
    let lang = app.config.language;
    let mut lines: Vec<Line<'static>> = vec![
        Line::from(Span::styled(
            Dict::system_environment(lang),
            Style::default().fg(MUTED),
        )),
        Line::from(""),
    ];

    lines.push(section("NVIDIA GPU"));
    if let Some(error) = &app.gpu_error {
        lines.push(Line::from(Span::styled(
            format!("  {}", Dict::nvml_unavailable(lang)),
            Style::default().fg(WARN),
        )));
        lines.push(detail(Dict::reason(lang, error)));
    } else if app.gpus.is_empty() {
        lines.push(detail(Dict::no_nvidia_gpu(lang)));
    } else {
        for gpu in &app.gpus {
            let usage = gpu.vram_usage_percent();
            lines.push(Line::from(Span::styled(
                format!("  {}", Dict::gpu_info(lang, gpu.index as usize, &gpu.name)),
                Style::default()
                    .fg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(detail(Dict::gpu_free_load_temp(
                lang,
                &format_mib(gpu.free_vram_mb, lang),
                &format_percent(gpu.utilization_percent, lang),
                &format_temperature(gpu.temperature_c, lang),
            )));
            let vram_text = Dict::vram_usage(
                lang,
                &usage_bar(usage, 20),
                &format_mib(gpu.used_vram_mb, lang),
                &format_mib(gpu.total_vram_mb, lang),
                usage,
            );
            lines.push(styled_usage_line(format!("  {vram_text}"), 20, usage));
        }
    }
    lines.push(Line::from(""));

    lines.push(section("RAM"));
    if let Some(ram) = &app.system.ram {
        let usage = ram.usage_percent();
        lines.push(detail(Dict::ram_info(
            lang,
            &format_mib(ram.total_mb(), lang),
            &format_mib(ram.available_mb(), lang),
            &format_mib(ram.used_mb(), lang),
            usage,
        )));
        lines.push(styled_usage_line(
            format!("  [{}] {usage}%", usage_bar(usage, 20)),
            20,
            usage,
        ));
    } else if let Some(error) = &app.system.ram_error {
        lines.push(Line::from(Span::styled(
            format!("  {}", Dict::no_data_with_error(lang, error)),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(detail(Dict::no_data(lang)));
    }
    lines.push(Line::from(""));

    lines.push(section("Ollama"));
    let ollama = &app.system.ollama;
    match &ollama.binary_path {
        Some(path) => lines.push(detail(Dict::ollama_binary(
            lang,
            &path.display().to_string(),
        ))),
        None => lines.push(Line::from(Span::styled(
            format!("  {}", Dict::ollama_binary_not_found(lang)),
            Style::default().fg(WARN),
        ))),
    }
    match &ollama.version {
        Some(version) => lines.push(detail(Dict::ollama_version(lang, version))),
        None => lines.push(detail(Dict::ollama_version_unknown(lang))),
    }
    if let Some(error) = &ollama.error {
        lines.push(Line::from(Span::styled(
            format!("  {}", Dict::error(lang, error)),
            Style::default().fg(ERROR),
        )));
    }
    lines.push(Line::from(""));

    lines.push(section(Dict::ports(lang)));
    if app.system.ports.is_empty() {
        lines.push(detail(Dict::no_data(lang)));
    } else {
        for port in &app.system.ports {
            let (state, style) = match &port.state {
                PortState::Available => (
                    Dict::port_free(lang).to_string(),
                    Style::default().fg(OK),
                ),
                PortState::Busy => (
                    Dict::port_busy_external(lang).to_string(),
                    Style::default().fg(ERROR),
                ),
                PortState::BusyByInstance => (
                    Dict::port_busy_by_instance(lang).to_string(),
                    Style::default().fg(ACCENT),
                ),
                PortState::Error(err) => (
                    Dict::port_error(lang, err),
                    Style::default().fg(ERROR),
                ),
            };
            let profiles = if port.profiles.is_empty() {
                Dict::default_label(lang).to_string()
            } else {
                port.profiles.join(", ")
            };
            lines.push(Line::from(vec![
                Span::raw(format!("  {}:{} [{}] — ", port.host, port.port, profiles)),
                Span::styled(state, style),
            ]));
        }
    }
    lines.push(Line::from(""));

    lines.push(section(Dict::disk_models(lang)));
    lines.push(detail(Dict::models_dir(
        lang,
        &app.config.models_dir.display().to_string(),
    )));
    if let Some(disk) = &app.system.disk {
        let usage = disk.usage_percent();
        lines.push(detail(Dict::disk_usage(
            lang,
            &format_bytes(disk.total_bytes, lang),
            &format_bytes(disk.available_bytes, lang),
            &format_bytes(disk.used_bytes, lang),
            usage,
        )));
        let disk_text = Dict::disk_bar_info(
            lang,
            &usage_bar(usage, 20),
            usage,
            &format_bytes(disk.available_bytes, lang),
            &format_bytes(disk.total_bytes, lang),
        );
        lines.push(styled_usage_line(format!("  {disk_text}"), 20, usage));
    } else if let Some(error) = &app.system.disk_error {
        lines.push(Line::from(Span::styled(
            format!("  {}", Dict::no_data_with_error(lang, error)),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(detail(Dict::no_data(lang)));
    }

    if let Some(message) = &app.status_message {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        )));
    }

    let block = active_panel_block(Dict::tab_system(lang));
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}
