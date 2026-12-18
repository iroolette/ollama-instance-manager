//! Вкладка «Монитор»: живой дашборд (ресурсы, инстансы, действия, логи).
//!
//! Только отрисовка состояния `App`: компактные шкалы GPU/RAM сверху,
//! таблица инстансов с выбором, кнопки управления, прокручиваемая панель
//! логов выбранного инстанса снизу. Возвращает кликабельные области кнопок.

use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};
use ratatui::Frame;

use crate::app::App;
use crate::gpu::GpuInfo;
use crate::monitor::RamInfo;
use crate::supervisor::{InstanceSnapshot, ServerStatus};
use crate::ui::widgets::{format_mib, format_percent, format_temperature, usage_bar};
use crate::ui::CommandButton;

/// Отрисовать экран вкладки «Монитор».
///
/// Возвращает кликабельные области кнопок действий (Запустить/Остановить/
/// Перезапустить) для добавления в [`crate::ui::UiLayout`].
pub fn draw(frame: &mut Frame, area: Rect, app: &App) -> Vec<(CommandButton, Rect)> {
    let gpu_lines = if app.gpu_error.is_some() || app.gpus.is_empty() {
        1u16
    } else {
        app.gpus.len() as u16
    };
    let resources_height = (gpu_lines.saturating_add(3)).clamp(4, 9);
    let chunks = Layout::vertical([
        Constraint::Length(resources_height),
        Constraint::Min(5),
        Constraint::Length(3),
        Constraint::Length(10),
    ])
    .split(area);

    draw_resources(
        frame,
        chunks[0],
        &app.gpus,
        app.gpu_error.as_deref(),
        app.system.ram.as_ref(),
    );
    draw_instances(frame, chunks[1], app);
    let buttons = draw_actions(frame, chunks[2]);
    draw_logs(frame, chunks[3], app);
    buttons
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

fn draw_instances(frame: &mut Frame, area: Rect, app: &App) {
    let header = Row::new(vec![
        Cell::from("Профиль"),
        Cell::from("Статус"),
        Cell::from("PID"),
        Cell::from("Загруженные модели (VRAM)"),
    ])
    .style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    );

    let names = app.profile_names();
    let rows: Vec<Row> = if names.is_empty() {
        vec![Row::new(vec![
            Cell::from("Профили не настроены"),
            Cell::from(""),
            Cell::from(""),
            Cell::from(""),
        ])]
    } else {
        names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let selected = index == app.monitor_selected;
                let row_style = if selected {
                    Style::default()
                        .fg(Color::Black)
                        .bg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                let snapshot: Option<&InstanceSnapshot> = app.instance_snapshot(name);

                let status_text = match snapshot.map(|snap| &snap.status) {
                    Some(ServerStatus::Error(message)) => format!("error: {message}"),
                    Some(status) => status.label().to_string(),
                    None => ServerStatus::Stopped.label().to_string(),
                };
                let status_style = match snapshot.map(|snap| &snap.status) {
                    Some(ServerStatus::Running) => Style::default().fg(Color::Green),
                    Some(ServerStatus::Starting) | Some(ServerStatus::Stopping) => {
                        Style::default().fg(Color::Yellow)
                    }
                    Some(ServerStatus::Error(_)) => Style::default().fg(Color::Red),
                    _ => Style::default().fg(Color::DarkGray),
                };
                let status_cell = Cell::from(status_text).style(if selected {
                    Style::default()
                } else {
                    status_style
                });

                let pid = snapshot
                    .and_then(|snap| snap.pid)
                    .map(|pid| pid.to_string())
                    .unwrap_or_else(|| "—".to_string());
                let models = match snapshot {
                    Some(snap) if !snap.loaded_models.is_empty() => snap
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
                        .join(", "),
                    _ => "—".to_string(),
                };

                Row::new(vec![
                    Cell::from(name.clone()),
                    status_cell,
                    Cell::from(pid),
                    Cell::from(models),
                ])
                .style(row_style)
            })
            .collect()
    };

    let widths = [
        Constraint::Percentage(25),
        Constraint::Length(18),
        Constraint::Length(8),
        Constraint::Min(10),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Инстансы (↑/↓ — выбор) "),
        );
    frame.render_widget(table, area);
}

fn draw_actions(frame: &mut Frame, area: Rect) -> Vec<(CommandButton, Rect)> {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Действия: s — запустить, o — остановить, r — перезапустить, PgUp/PgDn — логи ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::horizontal([Constraint::Ratio(1, 3); 3])
        .spacing(1)
        .split(inner);
    let buttons = [
        (CommandButton::MonitorStart, " s Запустить ", Color::Green),
        (CommandButton::MonitorStop, " o Остановить ", Color::Red),
        (
            CommandButton::MonitorRestart,
            " r Перезапустить ",
            Color::Yellow,
        ),
    ];

    let mut rects = Vec::with_capacity(buttons.len());
    for (index, (command, label, color)) in buttons.into_iter().enumerate() {
        let rect = chunks[index];
        let style = Style::default()
            .fg(Color::Black)
            .bg(color)
            .add_modifier(Modifier::BOLD);
        let paragraph = Paragraph::new(Line::from(label))
            .style(style)
            .alignment(Alignment::Center);
        frame.render_widget(paragraph, rect);
        rects.push((command, rect));
    }
    rects
}

fn draw_logs(frame: &mut Frame, area: Rect, app: &App) {
    let selected_name = app.selected_monitor_profile().map(|profile| profile.name.clone());
    let all_lines: Vec<&str> = selected_name
        .as_deref()
        .and_then(|name| app.logs.get(name))
        .map(|lines| lines.iter().map(String::as_str).collect())
        .unwrap_or_default();

    let visible = area.height.saturating_sub(2) as usize;
    let total = all_lines.len();
    let max_scroll = total.saturating_sub(visible);
    let scroll = app.monitor_log_scroll.min(max_scroll);
    let end = total.saturating_sub(scroll);
    let start = end.saturating_sub(visible);

    let mut lines: Vec<String> = all_lines[start..end]
        .iter()
        .map(|line| (*line).to_string())
        .collect();
    if lines.is_empty() {
        if selected_name.is_some() {
            lines.push("Логи инстанса пока пусты.".to_string());
        } else {
            lines.push("Профиль не выбран.".to_string());
        }
    }

    let title = match selected_name {
        Some(name) => {
            format!(" Логи: {name} (прокрутка {scroll}, PgUp/PgDn) ")
        }
        None => " Логи (профиль не выбран) ".to_string(),
    };
    let text: Vec<Line> = lines.iter().map(|line| Line::from(line.as_str())).collect();
    let block = Block::default().borders(Borders::ALL).title(title);
    frame.render_widget(Paragraph::new(text).block(block), area);
}
