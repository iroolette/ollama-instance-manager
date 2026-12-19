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
use ratatui::symbols::line;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, LineGauge, Paragraph};
use ratatui::Frame;

use crate::app::{App, Tab};
use crate::gpu::GpuInfo;
use crate::i18n::{Dict, Language};
use crate::monitor::{PortState, RamInfo, SystemInfo};
use crate::ui::theme::{ACCENT, ACCENT_BRIGHT, BORDER, ERROR, MUTED, OK, TEXT, WARN};
use crate::ui::widgets::{format_bytes, format_mib, format_temperature, usage_color};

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

/// Высота карточки GPU: рамка, шкалы VRAM/LOAD и строка объёмов.
const GPU_CARD_HEIGHT: u16 = 5;
/// Высота карточки RAM: рамка, итог, шкала, занято и доступно.
const RAM_CARD_HEIGHT: u16 = 6;

/// Содержимое карточки: текстовая строка или полноширинная шкала.
enum CardRow {
    /// Обычная строка текста.
    Text(Line<'static>),
    /// Шкала на всю внутреннюю ширину карточки.
    Gauge {
        /// Подпись метрики (VRAM, LOAD, RAM, DISK).
        label: &'static str,
        /// Заполнение в процентах; `None` — данных нет.
        percent: Option<u16>,
    },
}

/// Вкладка «Система»: симметричная сетка из трёх рядов по две карточки.
///
/// Ряды делятся пополам, поэтому левая и правая колонки заканчиваются на
/// одном уровне без пустых «провалов» между карточками.
fn draw_system(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    let gpu_count = app.gpus.len();
    let dual_gpu = gpu_count >= 2;
    let extra_gpus = gpu_count.saturating_sub(2) as u16;

    // Ряд 1: две карточки GPU. При одной карточке справа встаёт RAM, а при
    // трёх и более — остальные GPU компактно под первой.
    let row1_height = if extra_gpus > 0 {
        GPU_CARD_HEIGHT + extra_gpus + 2
    } else if dual_gpu {
        GPU_CARD_HEIGHT
    } else {
        RAM_CARD_HEIGHT
    };
    let rows = Layout::vertical([
        Constraint::Length(row1_height),
        Constraint::Length(RAM_CARD_HEIGHT),
        Constraint::Min(0),
    ])
    .split(area);

    let row1 = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(rows[0]);
    if extra_gpus > 0 {
        let left = Layout::vertical([Constraint::Length(GPU_CARD_HEIGHT), Constraint::Min(0)])
            .split(row1[0]);
        draw_gpu_card(frame, left[0], &app.gpus[0], lang);
        draw_extra_gpus_card(frame, left[1], &app.gpus[2..], lang);
        draw_gpu_card(frame, row1[1], &app.gpus[1], lang);
    } else if dual_gpu {
        draw_gpu_card(frame, row1[0], &app.gpus[0], lang);
        draw_gpu_card(frame, row1[1], &app.gpus[1], lang);
    } else {
        draw_gpu_slot(frame, row1[0], app, lang);
        draw_ram_card(frame, row1[1], &app.system, lang);
    }

    let row2 = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(rows[1]);
    if dual_gpu {
        draw_ram_card(frame, row2[0], &app.system, lang);
        draw_disk_card(frame, row2[1], &app.config.models_dir, &app.system, lang);
    } else {
        draw_ollama_card(frame, row2[0], &app.system, &app.status_message, lang);
        draw_disk_card(frame, row2[1], &app.config.models_dir, &app.system, lang);
    }

    if dual_gpu {
        let row3 = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(rows[2]);
        draw_ollama_card(frame, row3[0], &app.system, &app.status_message, lang);
        draw_ports_card(frame, row3[1], &app.system, lang);
    } else {
        // При одной GPU Ollama уже заняла место во втором ряду, поэтому
        // порты получают всю ширину нижнего ряда.
        draw_ports_card(frame, rows[2], &app.system, lang);
    }
}

/// Карточка с блоком и строками фиксированной высоты.
fn draw_card(
    frame: &mut Frame,
    area: Rect,
    block: Block<'static>,
    rows: Vec<CardRow>,
    lang: Language,
) {
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() || rows.is_empty() {
        return;
    }
    let constraints = vec![Constraint::Length(1); rows.len()];
    let chunks = Layout::vertical(constraints).split(inner);
    for (row, chunk) in rows.into_iter().zip(chunks.iter()) {
        match row {
            CardRow::Text(line) => {
                frame.render_widget(
                    Paragraph::new(line).style(Style::default().fg(TEXT)),
                    *chunk,
                );
            }
            CardRow::Gauge { label, percent } => {
                draw_metric_gauge(frame, *chunk, label, percent, lang);
            }
        }
    }
}

/// Полноширинная шкала: подпись с процентом слева, линия до правого края.
fn draw_metric_gauge(
    frame: &mut Frame,
    area: Rect,
    label: &str,
    percent: Option<u16>,
    lang: Language,
) {
    if area.is_empty() {
        return;
    }
    let value = percent.unwrap_or(0).min(100);
    let text = match percent {
        Some(percent) => format!("{label} {}%", percent.min(100)),
        None => format!("{label} {}", Dict::n_a(lang)),
    };
    let gauge = LineGauge::default()
        .ratio(f64::from(value) / 100.0)
        .label(Line::from(Span::styled(
            format!("{text} "),
            Style::default().fg(MUTED),
        )))
        .line_set(line::THICK)
        .filled_style(
            Style::default()
                .fg(usage_color(value))
                .add_modifier(Modifier::BOLD),
        )
        .unfilled_style(Style::default().fg(BORDER));
    frame.render_widget(gauge, area);
}

/// Левая карточка первого ряда: GPU 0 либо заглушка при отсутствии NVML.
fn draw_gpu_slot(frame: &mut Frame, area: Rect, app: &App, lang: Language) {
    if app.gpu_error.is_none() && !app.gpus.is_empty() {
        draw_gpu_card(frame, area, &app.gpus[0], lang);
        return;
    }
    let block = theme::panel_block("NVIDIA GPU");
    let rows = if let Some(error) = &app.gpu_error {
        vec![
            CardRow::Text(Line::from(Span::styled(
                Dict::nvml_unavailable(lang),
                Style::default().fg(WARN),
            ))),
            CardRow::Text(Line::from(Span::styled(
                Dict::reason(lang, error),
                Style::default().fg(MUTED),
            ))),
        ]
    } else {
        vec![CardRow::Text(Line::from(Span::styled(
            Dict::no_nvidia_gpu(lang),
            Style::default().fg(MUTED),
        )))]
    };
    draw_card(frame, area, block, rows, lang);
}

/// Карточка одной NVIDIA GPU: полноширинные шкалы VRAM и LOAD.
fn draw_gpu_card(frame: &mut Frame, area: Rect, gpu: &GpuInfo, lang: Language) {
    let block = theme::panel_block(Dict::gpu_info(lang, gpu.index as usize, &gpu.name));
    let usage = gpu.vram_usage_percent();
    let util = gpu.utilization_percent.map(|value| value.min(100) as u16);
    let temp_color = match gpu.temperature_c {
        Some(temp) if temp >= 85 => ERROR,
        Some(temp) if temp >= 70 => WARN,
        _ => OK,
    };
    let rows = vec![
        CardRow::Gauge {
            label: "VRAM",
            percent: Some(usage),
        },
        CardRow::Gauge {
            label: "LOAD",
            percent: util,
        },
        CardRow::Text(Line::from(vec![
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
        ])),
    ];
    draw_card(frame, area, block, rows, lang);
}

/// Компактная карточка для GPU начиная с третьей: по строке на устройство.
fn draw_extra_gpus_card(frame: &mut Frame, area: Rect, gpus: &[GpuInfo], lang: Language) {
    let block = theme::panel_block("NVIDIA GPU");
    let rows = gpus
        .iter()
        .map(|gpu| {
            CardRow::Text(Line::from(vec![
                Span::styled(
                    format!("GPU {} ", gpu.index),
                    Style::default()
                        .fg(ACCENT_BRIGHT)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(gpu.name.clone(), Style::default().fg(TEXT)),
                Span::styled("  ·  ", Style::default().fg(MUTED)),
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
                    format_temperature(gpu.temperature_c, lang),
                    Style::default().fg(TEXT),
                ),
            ]))
        })
        .collect();
    draw_card(frame, area, block, rows, lang);
}

fn draw_ram_card(frame: &mut Frame, area: Rect, system: &SystemInfo, lang: Language) {
    let block = theme::panel_block("RAM");
    let rows = if let Some(ram) = &system.ram {
        ram_rows(ram, lang)
    } else if let Some(error) = &system.ram_error {
        vec![CardRow::Text(Line::from(Span::styled(
            Dict::no_data_with_error(lang, error),
            Style::default().fg(ERROR),
        )))]
    } else {
        vec![CardRow::Text(Line::from(Span::styled(
            Dict::no_data(lang),
            Style::default().fg(MUTED),
        )))]
    };
    draw_card(frame, area, block, rows, lang);
}

fn ram_rows(ram: &RamInfo, lang: Language) -> Vec<CardRow> {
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
        CardRow::Text(Line::from(vec![
            Span::styled(format!("{total_label}: "), Style::default().fg(MUTED)),
            Span::styled(total, Style::default().fg(TEXT)),
        ])),
        CardRow::Gauge {
            label: "RAM",
            percent: Some(usage),
        },
        CardRow::Text(Line::from(vec![
            Span::styled(format!("{used_label}: "), Style::default().fg(MUTED)),
            Span::styled(used, Style::default().fg(TEXT)),
            Span::styled(
                format!(" ({usage}%)"),
                Style::default()
                    .fg(usage_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ])),
        CardRow::Text(Line::from(vec![
            Span::styled(
                format!("{available_label}: "),
                Style::default().fg(MUTED),
            ),
            Span::styled(available, Style::default().fg(ACCENT_BRIGHT)),
        ])),
    ]
}

fn draw_ollama_card(
    frame: &mut Frame,
    area: Rect,
    system: &SystemInfo,
    status_message: &Option<String>,
    lang: Language,
) {
    let block = theme::panel_block("Ollama");
    let ollama = &system.ollama;
    let mut rows = Vec::new();
    match &ollama.binary_path {
        Some(path) => rows.push(CardRow::Text(Line::from(Dict::ollama_binary(
            lang,
            &path.display().to_string(),
        )))),
        None => rows.push(CardRow::Text(Line::from(Span::styled(
            Dict::ollama_binary_not_found(lang),
            Style::default().fg(WARN),
        )))),
    }
    match &ollama.version {
        Some(version) => rows.push(CardRow::Text(Line::from(Span::styled(
            Dict::ollama_version(lang, version),
            Style::default()
                .fg(ACCENT_BRIGHT)
                .add_modifier(Modifier::BOLD),
        )))),
        None => rows.push(CardRow::Text(Line::from(Span::styled(
            Dict::ollama_version_unknown(lang),
            Style::default().fg(MUTED),
        )))),
    }
    if let Some(error) = &ollama.error {
        rows.push(CardRow::Text(Line::from(Span::styled(
            Dict::error(lang, error),
            Style::default().fg(ERROR),
        ))));
    }
    if let Some(message) = status_message {
        rows.push(CardRow::Text(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        ))));
    }
    draw_card(frame, area, block, rows, lang);
}

fn draw_ports_card(frame: &mut Frame, area: Rect, system: &SystemInfo, lang: Language) {
    let block = theme::panel_block(Dict::ports(lang));
    let rows: Vec<CardRow> = if system.ports.is_empty() {
        vec![CardRow::Text(Line::from(Span::styled(
            Dict::no_data(lang),
            Style::default().fg(MUTED),
        )))]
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
                CardRow::Text(Line::from(vec![
                    Span::styled(
                        "● ",
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{}:{} [{}]", port.host, port.port, profiles),
                        Style::default().fg(TEXT),
                    ),
                    Span::styled(format!(" — {state}"), Style::default().fg(color)),
                ]))
            })
            .collect()
    };
    draw_card(frame, area, block, rows, lang);
}

fn draw_disk_card(
    frame: &mut Frame,
    area: Rect,
    models_dir: &std::path::Path,
    system: &SystemInfo,
    lang: Language,
) {
    let block = theme::panel_block(Dict::disk_models(lang));
    let mut rows = vec![CardRow::Text(Line::from(Dict::models_dir(
        lang,
        &models_dir.display().to_string(),
    )))];
    if let Some(disk) = &system.disk {
        let usage = disk.usage_percent();
        rows.push(CardRow::Text(Line::from(Dict::disk_usage(
            lang,
            &format_bytes(disk.total_bytes, lang),
            &format_bytes(disk.available_bytes, lang),
            &format_bytes(disk.used_bytes, lang),
            usage,
        ))));
        rows.push(CardRow::Gauge {
            label: "DISK",
            percent: Some(usage),
        });
    } else if let Some(error) = &system.disk_error {
        rows.push(CardRow::Text(Line::from(Span::styled(
            Dict::no_data_with_error(lang, error),
            Style::default().fg(ERROR),
        ))));
    } else {
        rows.push(CardRow::Text(Line::from(Span::styled(
            Dict::no_data(lang),
            Style::default().fg(MUTED),
        ))));
    }
    draw_card(frame, area, block, rows, lang);
}
