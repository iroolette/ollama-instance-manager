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

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::{App, Tab};
use crate::i18n::{Dict, Language};
use crate::monitor::{PortState, RamInfo, SystemInfo};
use crate::ui::theme::{ACCENT, ACCENT_BRIGHT, ERROR, MUTED, OK, TEXT, WARN};
use crate::ui::widgets::{
    format_bytes, format_mib, format_temperature, usage_bar_spans, usage_color,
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
    let mut profile_details = None;
    let mut profile_fields = Vec::new();
    let mut models_table = None;
    let mut monitor_table = None;
    match app.active_tab {
        Tab::System => draw_system(frame, body, app),
        Tab::Profiles => {
            let regions = profiles::draw(frame, body, app);
            profile_table = regions.table;
            profile_details = regions.details;
            profile_fields = regions.fields;
        }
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
        profile_details,
        profile_fields,
        models_table,
        monitor_table,
    }
}

/// Вкладка «Система»: двухколоночная сетка карточек (GPU слева, сервисы справа).
fn draw_system(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    let columns = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);
    draw_system_gpus(frame, columns[0], app, lang);
    draw_system_status(frame, columns[1], app, lang);
}

/// Левая колонка: отдельная скруглённая карточка на каждую NVIDIA GPU.
fn draw_system_gpus(frame: &mut Frame, area: Rect, app: &App, lang: Language) {
    if let Some(error) = &app.gpu_error {
        let block = theme::panel_block("NVIDIA GPU");
        let lines = vec![
            Line::from(Span::styled(
                Dict::nvml_unavailable(lang),
                Style::default().fg(WARN),
            )),
            Line::from(Span::styled(
                Dict::reason(lang, error),
                Style::default().fg(MUTED),
            )),
        ];
        let chunks = Layout::vertical([Constraint::Length(4)]).split(area);
        frame.render_widget(
            Paragraph::new(lines)
                .style(Style::default().fg(TEXT))
                .block(block),
            chunks[0],
        );
        return;
    }
    if app.gpus.is_empty() {
        let block = theme::panel_block("NVIDIA GPU");
        let lines = vec![Line::from(Span::styled(
            Dict::no_nvidia_gpu(lang),
            Style::default().fg(MUTED),
        ))];
        let chunks = Layout::vertical([Constraint::Length(4)]).split(area);
        frame.render_widget(
            Paragraph::new(lines)
                .style(Style::default().fg(TEXT))
                .block(block),
            chunks[0],
        );
        return;
    }

    let mut constraints: Vec<Constraint> =
        app.gpus.iter().map(|_| Constraint::Length(5)).collect();
    if app.status_message.is_some() {
        constraints.push(Constraint::Length(3));
    }
    let chunks = Layout::vertical(constraints).split(area);

    for (index, gpu) in app.gpus.iter().enumerate() {
        let chunk = chunks[index];
        let block = theme::panel_block(Dict::gpu_info(lang, gpu.index as usize, &gpu.name));
        let inner = block.inner(chunk);
        let bar_width = (inner.width as usize).saturating_sub(13).clamp(8, 32);
        let usage = gpu.vram_usage_percent();
        let util = gpu
            .utilization_percent
            .map(|value| value.min(100) as u16);
        let temp_color = match gpu.temperature_c {
            Some(temp) if temp >= 85 => ERROR,
            Some(temp) if temp >= 70 => WARN,
            _ => OK,
        };
        let lines = vec![
            metric_bar_line("VRAM", Some(usage), bar_width),
            metric_bar_line("LOAD", util, bar_width),
            Line::from(vec![
                Span::styled(
                    format!(
                        "{} / {}",
                        format_mib(gpu.used_vram_mb, lang),
                        format_mib(gpu.total_vram_mb, lang)
                    ),
                    Style::default().fg(TEXT),
                ),
                Span::styled("  ·  ", Style::default().fg(MUTED)),
                Span::styled(
                    format!("{} ", if lang == Language::Ru { "свободно" } else { "free" }),
                    Style::default().fg(MUTED),
                ),
                Span::styled(
                    format_mib(gpu.free_vram_mb, lang),
                    Style::default().fg(TEXT),
                ),
                Span::styled("  ·  ", Style::default().fg(MUTED)),
                Span::styled(
                    format_temperature(gpu.temperature_c, lang),
                    Style::default()
                        .fg(temp_color)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
        ];
        frame.render_widget(
            Paragraph::new(lines)
                .style(Style::default().fg(TEXT))
                .block(block),
            chunk,
        );
    }

    if let Some(message) = &app.status_message {
        let chunk = chunks[app.gpus.len()];
        let block = theme::panel_block(Dict::tab_system(lang));
        frame.render_widget(
            Paragraph::new(Span::styled(
                message.clone(),
                Style::default().fg(WARN),
            ))
            .style(Style::default().fg(TEXT))
            .block(block),
            chunk,
        );
    }
}

/// Правая колонка: карточки RAM, Ollama, порты и диск.
fn draw_system_status(frame: &mut Frame, area: Rect, app: &App, lang: Language) {
    // RAM — доминирующая карточка колонки; порты подстраиваются под число
    // строк, чтобы под списком не оставалось пустого «провала», а диск
    // заполняет оставшуюся высоту до низа колонки.
    let fixed_height = 6u16 + 5u16;
    let disk_min = 5u16;
    let max_ports_height = area
        .height
        .saturating_sub(fixed_height + disk_min)
        .max(3);
    let ports_height = ((app.system.ports.len().max(1) as u16) + 2)
        .clamp(3, 6)
        .min(max_ports_height);
    let chunks = Layout::vertical([
        Constraint::Length(6),
        Constraint::Length(5),
        Constraint::Length(ports_height),
        Constraint::Min(disk_min),
    ])
    .split(area);
    draw_ram_card(frame, chunks[0], &app.system, lang);
    draw_ollama_card(frame, chunks[1], &app.system, lang);
    draw_ports_card(frame, chunks[2], &app.system, lang);
    draw_disk_card(frame, chunks[3], &app.config.models_dir, &app.system, lang);
}

fn draw_ram_card(frame: &mut Frame, area: Rect, system: &SystemInfo, lang: Language) {
    let block = theme::panel_block("RAM");
    let bar_width = (block.inner(area).width as usize)
        .saturating_sub(11)
        .max(8);
    let lines = if let Some(ram) = &system.ram {
        ram_lines(ram, lang, bar_width)
    } else if let Some(error) = &system.ram_error {
        vec![Line::from(Span::styled(
            Dict::no_data_with_error(lang, error),
            Style::default().fg(ERROR),
        ))]
    } else {
        vec![Line::from(Span::styled(
            Dict::no_data(lang),
            Style::default().fg(MUTED),
        ))]
    };
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

fn ram_lines(ram: &RamInfo, lang: Language, bar_width: usize) -> Vec<Line<'static>> {
    let usage = ram.usage_percent();
    let total = format_mib(ram.total_mb(), lang);
    let available = format_mib(ram.available_mb(), lang);
    let used = format_mib(ram.used_mb(), lang);
    let (total_label, used_label, available_label) = match lang {
        Language::En => ("Total", "Used", "Available"),
        Language::Ru => ("Всего", "Занято", "Доступно"),
    };
    let usage_color = usage_color(usage);
    vec![
        Line::from(vec![
            Span::styled(format!("{total_label}: "), Style::default().fg(MUTED)),
            Span::styled(total, Style::default().fg(TEXT)),
        ]),
        metric_bar_line("RAM", Some(usage), bar_width),
        Line::from(vec![
            Span::styled(format!("{used_label}: "), Style::default().fg(MUTED)),
            Span::styled(used, Style::default().fg(TEXT)),
            Span::styled(
                format!(" ({usage}%)"),
                Style::default()
                    .fg(usage_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled(
                format!("{available_label}: "),
                Style::default().fg(MUTED),
            ),
            Span::styled(available, Style::default().fg(ACCENT_BRIGHT)),
        ]),
    ]
}

fn draw_ollama_card(frame: &mut Frame, area: Rect, system: &SystemInfo, lang: Language) {
    let block = theme::panel_block("Ollama");
    let ollama = &system.ollama;
    let mut lines = Vec::new();
    match &ollama.binary_path {
        Some(path) => lines.push(Line::from(Dict::ollama_binary(
            lang,
            &path.display().to_string(),
        ))),
        None => lines.push(Line::from(Span::styled(
            Dict::ollama_binary_not_found(lang),
            Style::default().fg(WARN),
        ))),
    }
    match &ollama.version {
        Some(version) => lines.push(Line::from(Span::styled(
            Dict::ollama_version(lang, version),
            Style::default()
                .fg(ACCENT_BRIGHT)
                .add_modifier(Modifier::BOLD),
        ))),
        None => lines.push(Line::from(Span::styled(
            Dict::ollama_version_unknown(lang),
            Style::default().fg(MUTED),
        ))),
    }
    if let Some(error) = &ollama.error {
        lines.push(Line::from(Span::styled(
            Dict::error(lang, error),
            Style::default().fg(ERROR),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

fn draw_ports_card(frame: &mut Frame, area: Rect, system: &SystemInfo, lang: Language) {
    let block = theme::panel_block(Dict::ports(lang));
    let lines: Vec<Line<'static>> = if system.ports.is_empty() {
        vec![Line::from(Span::styled(
            Dict::no_data(lang),
            Style::default().fg(MUTED),
        ))]
    } else {
        system
            .ports
            .iter()
            .map(|port| {
                let (state, color) = match &port.state {
                    PortState::Available => (Dict::port_free(lang).to_string(), OK),
                    PortState::Busy => (Dict::port_busy_external(lang).to_string(), ERROR),
                    PortState::BusyByInstance => {
                        (Dict::port_busy_by_instance(lang).to_string(), ACCENT)
                    }
                    PortState::Error(err) => (Dict::port_error(lang, err), ERROR),
                };
                let profiles = if port.profiles.is_empty() {
                    Dict::default_label(lang).to_string()
                } else {
                    port.profiles.join(", ")
                };
                Line::from(vec![
                    Span::styled(
                        "● ",
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{}:{} [{}]", port.host, port.port, profiles),
                        Style::default().fg(TEXT),
                    ),
                    Span::styled(format!(" — {state}"), Style::default().fg(color)),
                ])
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

fn draw_disk_card(
    frame: &mut Frame,
    area: Rect,
    models_dir: &std::path::Path,
    system: &SystemInfo,
    lang: Language,
) {
    let block = theme::panel_block(Dict::disk_models(lang));
    let bar_width = (block.inner(area).width as usize)
        .saturating_sub(13)
        .clamp(8, 32);
    let mut lines = vec![Line::from(Dict::models_dir(
        lang,
        &models_dir.display().to_string(),
    ))];
    if let Some(disk) = &system.disk {
        let usage = disk.usage_percent();
        lines.push(Line::from(Dict::disk_usage(
            lang,
            &format_bytes(disk.total_bytes, lang),
            &format_bytes(disk.available_bytes, lang),
            &format_bytes(disk.used_bytes, lang),
            usage,
        )));
        lines.push(metric_bar_line("DISK", Some(usage), bar_width));
    } else if let Some(error) = &system.disk_error {
        lines.push(Line::from(Span::styled(
            Dict::no_data_with_error(lang, error),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            Dict::no_data(lang),
            Style::default().fg(MUTED),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

/// Крупная цветная шкала с подписью и процентом (либо `n/a`).
fn metric_bar_line(label: &str, percent: Option<u16>, bar_width: usize) -> Line<'static> {
    let value = percent.unwrap_or(0).min(100);
    let color = usage_color(value);
    let mut spans = vec![Span::styled(
        format!("{label:<5} "),
        Style::default().fg(MUTED),
    )];
    spans.extend(usage_bar_spans(value, bar_width));
    match percent {
        Some(percent) => spans.push(Span::styled(
            format!(" {:>3}%", percent.min(100)),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )),
        None => spans.push(Span::styled(
            " n/a",
            Style::default().fg(MUTED),
        )),
    }
    Line::from(spans)
}
