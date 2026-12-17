//! Вкладка «Монитор»: живой дашборд (ресурсы, инстансы, логи).
//!
//! Только отрисовка состояния `App`: компактные шкалы GPU/RAM сверху,
//! таблица инстансов в центре и прокручиваемая панель логов снизу.

use std::collections::BTreeMap;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};
use ratatui::Frame;

use crate::gpu::GpuInfo;
use crate::monitor::{RamInfo, SystemInfo};
use crate::supervisor::{InstanceSnapshot, ServerStatus};
use crate::ui::widgets::{format_mib, format_percent, format_temperature, usage_bar};

/// Отрисовать экран вкладки «Монитор».
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    gpus: &[GpuInfo],
    gpu_error: Option<&str>,
    system: &SystemInfo,
    instances: &[InstanceSnapshot],
    logs: &BTreeMap<String, Vec<String>>,
) {
    let gpu_lines = if gpu_error.is_some() || gpus.is_empty() {
        1u16
    } else {
        gpus.len() as u16
    };
    let resources_height = (gpu_lines.saturating_add(3)).clamp(4, 9);
    let chunks = Layout::vertical([
        Constraint::Length(resources_height),
        Constraint::Min(5),
        Constraint::Length(8),
    ])
    .split(area);

    draw_resources(frame, chunks[0], gpus, gpu_error, system.ram.as_ref());
    draw_instances(frame, chunks[1], instances);
    draw_logs(frame, chunks[2], logs);
}

fn draw_resources(
    frame: &mut Frame,
    area: Rect,
    gpus: &[GpuInfo],
    gpu_error: Option<&str>,
    ram: Option<&RamInfo>,
) {
    let mut lines: Vec<Line> = Vec::new();

    if let Some(error) = gpu_error {
        lines.push(Line::from(format!("GPU: NVML недоступен — {error}")));
    } else if gpus.is_empty() {
        lines.push(Line::from("GPU: не обнаружены"));
    } else {
        for gpu in gpus {
            let usage = gpu.vram_usage_percent();
            lines.push(Line::from(format!(
                "GPU{} {} [{}] {}% {} / {} | загрузка {} | {}",
                gpu.index,
                gpu.name,
                usage_bar(usage, 14),
                usage,
                format_mib(gpu.used_vram_mb),
                format_mib(gpu.total_vram_mb),
                format_percent(gpu.utilization_percent),
                format_temperature(gpu.temperature_c),
            )));
        }
    }

    match ram {
        Some(ram) => {
            let usage = ram.usage_percent();
            lines.push(Line::from(format!(
                "RAM [{}] {}% | {} / {} | свободно {}",
                usage_bar(usage, 14),
                usage,
                format_mib(ram.used_mb()),
                format_mib(ram.total_mb()),
                format_mib(ram.available_mb()),
            )));
        }
        None => lines.push(Line::from("RAM: нет данных")),
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Ресурсы (GPU / RAM) ");
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_instances(frame: &mut Frame, area: Rect, instances: &[InstanceSnapshot]) {
    let header = Row::new(vec![
        Cell::from("Профиль"),
        Cell::from("Статус"),
        Cell::from("PID"),
        Cell::from("Загруженные модели (VRAM)"),
    ])
    .style(Style::default().add_modifier(Modifier::BOLD));

    let rows: Vec<Row> = if instances.is_empty() {
        vec![Row::new(vec![
            Cell::from("Инстансы не запущены / не настроены"),
            Cell::from(""),
            Cell::from(""),
            Cell::from(""),
        ])]
    } else {
        instances
            .iter()
            .map(|instance| {
                let status = match &instance.status {
                    ServerStatus::Error(message) => format!("error: {message}"),
                    other => other.label().to_string(),
                };
                let pid = instance
                    .pid
                    .map(|pid| pid.to_string())
                    .unwrap_or_else(|| "—".to_string());
                let models = if instance.loaded_models.is_empty() {
                    "—".to_string()
                } else {
                    instance
                        .loaded_models
                        .iter()
                        .map(|model| {
                            format!(
                                "{} [{}]",
                                model.name,
                                format_mib(model.size_vram / (1024 * 1024))
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                Row::new(vec![
                    Cell::from(instance.profile_name.clone()),
                    Cell::from(status),
                    Cell::from(pid),
                    Cell::from(models),
                ])
            })
            .collect()
    };

    let widths = [
        Constraint::Percentage(25),
        Constraint::Length(14),
        Constraint::Length(8),
        Constraint::Min(10),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .block(Block::default().borders(Borders::ALL).title(" Инстансы "));
    frame.render_widget(table, area);
}

fn draw_logs(frame: &mut Frame, area: Rect, logs: &BTreeMap<String, Vec<String>>) {
    let mut lines: Vec<String> = Vec::new();
    for (profile_name, entries) in logs {
        for entry in entries {
            lines.push(format!("[{profile_name}] {entry}"));
        }
    }

    let visible = area.height.saturating_sub(2) as usize;
    if lines.len() > visible {
        let skip = lines.len() - visible;
        lines.drain(0..skip);
    }
    if lines.is_empty() {
        lines.push("Логи инстансов пока пусты.".to_string());
    }

    let text: Vec<Line> = lines.iter().map(|line| Line::from(line.as_str())).collect();
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Логи (последние строки) ");
    frame.render_widget(Paragraph::new(text).block(block), area);
}
