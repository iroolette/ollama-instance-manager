//! Вкладка «Монитор»: живой дашборд (ресурсы, инстансы, действия, логи).
//!
//! Только отрисовка состояния `App`: компактные шкалы GPU/RAM сверху,
//! таблица инстансов с выбором, кнопки управления, прокручиваемая панель
//! логов выбранного инстанса снизу. Возвращает кликабельные области кнопок.

use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Cell, Padding, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::app::App;
use crate::gpu::GpuInfo;
use crate::i18n::{Dict, Language};
use crate::monitor::RamInfo;
use crate::supervisor::{InstanceSnapshot, ServerStatus};
use crate::ui::theme::{self, ERROR, MUTED, OK, TEXT, WARN};
use crate::ui::widgets::{
    format_mib, format_percent, format_temperature, panel_block, selected_row_style,
    split_key_label, styled_usage_line, table_header_style, usage_bar, TableRowsArea,
};
use crate::ui::CommandButton;

/// Отрисовать экран вкладки «Монитор».
///
/// Возвращает кликабельные области кнопок действий (Запустить/Остановить/
/// Перезапустить) для добавления в [`crate::ui::UiLayout`] и область строк
/// таблицы инстансов для обработки кликов мышью.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    app: &App,
) -> (Vec<(CommandButton, Rect)>, Option<TableRowsArea>) {
    let lang = app.config.language;
    let gpu_lines = if app.gpu_error.is_some() || app.gpus.is_empty() {
        1u16
    } else {
        app.gpus.len() as u16
    };
    let resources_height = (gpu_lines.saturating_add(3)).clamp(4, 9);
    let profile_rows = app.profile_names().len() as u16;
    // Таблица инстансов показывает по строке на профиль (минимум 5 строк),
    // а всё оставшееся место снизу отдаётся панели логов.
    let desired_instances = profile_rows.max(5).saturating_add(3);
    let max_instances = area
        .height
        .saturating_sub(resources_height)
        .saturating_sub(3)
        .saturating_sub(3)
        .max(5);
    let instances_height = desired_instances.min(max_instances).max(5);
    let chunks = Layout::vertical([
        Constraint::Length(resources_height),
        Constraint::Length(instances_height),
        Constraint::Length(3),
        Constraint::Min(3),
    ])
    .split(area);

    draw_resources(
        frame,
        chunks[0],
        &app.gpus,
        app.gpu_error.as_deref(),
        app.system.ram.as_ref(),
        lang,
    );
    let rows = draw_instances(frame, chunks[1], app);
    let buttons = draw_actions(frame, chunks[2], lang);
    draw_logs(frame, chunks[3], app);
    (buttons, rows)
}

fn draw_resources(
    frame: &mut Frame,
    area: Rect,
    gpus: &[GpuInfo],
    gpu_error: Option<&str>,
    ram: Option<&RamInfo>,
    lang: Language,
) {
    let mut lines: Vec<Line> = Vec::new();

    if let Some(error) = gpu_error {
        lines.push(Line::from(Span::styled(
            Dict::gpu_nvml_error(lang, error),
            Style::default().fg(ERROR),
        )));
    } else if gpus.is_empty() {
        lines.push(Line::from(Span::styled(
            Dict::gpu_not_detected(lang),
            Style::default().fg(MUTED),
        )));
    } else {
        for gpu in gpus {
            let usage = gpu.vram_usage_percent();
            let text = Dict::gpu_monitor_line(
                lang,
                gpu.index as usize,
                &gpu.name,
                &usage_bar(usage, 14),
                usage,
                &format_mib(gpu.used_vram_mb, lang),
                &format_mib(gpu.total_vram_mb, lang),
                &format_percent(gpu.utilization_percent, lang),
                &format_temperature(gpu.temperature_c, lang),
            );
            lines.push(styled_usage_line(text, 14, usage));
        }
    }

    match ram {
        Some(ram) => {
            let usage = ram.usage_percent();
            let text = Dict::ram_monitor_line(
                lang,
                &usage_bar(usage, 14),
                usage,
                &format_mib(ram.used_mb(), lang),
                &format_mib(ram.total_mb(), lang),
                &format_mib(ram.available_mb(), lang),
            );
            lines.push(styled_usage_line(text, 14, usage));
        }
        None => lines.push(Line::from(Span::styled(
            Dict::ram_no_data(lang),
            Style::default().fg(MUTED),
        ))),
    }

    let block = panel_block(Dict::resources_panel(lang));
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

fn draw_instances(frame: &mut Frame, area: Rect, app: &App) -> Option<TableRowsArea> {
    let lang = app.config.language;
    let header = Row::new(vec![
        Cell::from(Dict::table_profile_col(lang)),
        Cell::from(Dict::table_status(lang)),
        Cell::from("PID"),
        Cell::from(Dict::table_loaded_models(lang)),
    ])
    .style(table_header_style());

    let names = app.profile_names();
    let rows: Vec<Row> = if names.is_empty() {
        vec![Row::new(vec![
            Cell::from(Dict::no_profiles(lang)),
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
                    selected_row_style()
                } else {
                    Style::default()
                };
                let snapshot: Option<&InstanceSnapshot> = app.instance_snapshot(name);

                let status_text = match snapshot.map(|snap| &snap.status) {
                    Some(ServerStatus::Error(message)) => Dict::status_error(lang, message),
                    Some(ServerStatus::Stopped) => Dict::status_stopped(lang).to_string(),
                    Some(ServerStatus::Starting) => Dict::status_starting(lang).to_string(),
                    Some(ServerStatus::Running) => Dict::status_running(lang).to_string(),
                    Some(ServerStatus::Stopping) => Dict::status_stopping(lang).to_string(),
                    None => Dict::status_stopped(lang).to_string(),
                };
                let status_style = match snapshot.map(|snap| &snap.status) {
                    Some(ServerStatus::Running) => Style::default().fg(OK),
                    Some(ServerStatus::Starting) | Some(ServerStatus::Stopping) => {
                        Style::default().fg(WARN)
                    }
                    Some(ServerStatus::Error(_)) => Style::default().fg(ERROR),
                    _ => Style::default().fg(MUTED),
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
                                format_mib(model.size_vram / (1024 * 1024), lang)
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
        Constraint::Fill(2),
        Constraint::Length(16),
        Constraint::Length(8),
        Constraint::Fill(3),
    ];
    // Заголовок состоит из одной строки (Row::height по умолчанию равен 1).
    let header_height = 1;
    let block = theme::active_panel_block(Dict::instances_panel(lang));
    let inner = block.inner(area);
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(1)
        .style(Style::default().fg(TEXT))
        .block(block);
    if names.is_empty() {
        frame.render_widget(table, area);
        return None;
    }
    let mut state = TableState::default()
        .with_offset(app.monitor_table_offset)
        .with_selected(Some(app.monitor_selected));
    frame.render_stateful_widget(table, area, &mut state);
    Some(TableRowsArea::new(
        inner,
        header_height,
        state.offset(),
        names.len(),
    ))
}

fn draw_actions(frame: &mut Frame, area: Rect, lang: Language) -> Vec<(CommandButton, Rect)> {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::BORDER))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let buttons = [
        (CommandButton::MonitorStart, Dict::action_start(lang), OK),
        (CommandButton::MonitorStop, Dict::action_stop(lang), ERROR),
        (
            CommandButton::MonitorRestart,
            Dict::action_restart(lang),
            WARN,
        ),
    ];
    let constraints: Vec<Constraint> = buttons
        .iter()
        .map(|(_, label, _)| {
            let cells = label.chars().count().min(u16::MAX as usize) as u16;
            Constraint::Fill(cells.max(1))
        })
        .collect();
    let chunks = Layout::horizontal(constraints).spacing(1).split(inner);

    let mut rects = Vec::with_capacity(buttons.len());
    for (index, (command, label, color)) in buttons.into_iter().enumerate() {
        let rect = chunks[index];
        let (key, caption) = split_key_label(label);
        let line = theme::action_badge_line(key, caption, color);
        let paragraph = Paragraph::new(line).alignment(Alignment::Center);
        frame.render_widget(paragraph, rect);
        rects.push((command, rect));
    }
    rects
}

fn draw_logs(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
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
            lines.push(Dict::logs_empty(lang).to_string());
        } else {
            lines.push(Dict::logs_no_profile(lang).to_string());
        }
    }

    let title = match selected_name {
        Some(name) => Dict::logs_title(lang, &name, scroll),
        None => Dict::logs_title_no_profile(lang).to_string(),
    };
    let empty = all_lines.is_empty();
    let text: Vec<Line> = lines
        .iter()
        .map(|line| {
            let style = if empty {
                Style::default().fg(MUTED)
            } else {
                log_line_style(line)
            };
            Line::from(Span::styled(line.clone(), style))
        })
        .collect();
    let block = panel_block(title);
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

/// Цвет строки лога по смыслу сообщения.
fn log_line_style(line: &str) -> Style {
    let lower = line.to_lowercase();
    if line.contains("ERR") || lower.contains("error") || lower.contains("failed") {
        Style::default().fg(Color::Red)
    } else if line.contains("WARN") || lower.contains("warning") {
        Style::default().fg(Color::Yellow)
    } else if lower.contains("prompt processing") || lower.contains("cached") {
        Style::default().fg(Color::LightCyan)
    } else if line.contains("[GIN]") {
        Style::default().fg(Color::Gray)
    } else {
        Style::default().fg(TEXT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    #[test]
    fn instances_table_headers_fit_both_languages() {
        use crate::config::test_support::TempDir;
        use tokio::sync::mpsc;

        for lang in [Language::En, Language::Ru] {
            let temp = TempDir::new();
            let (tx, _rx) = mpsc::unbounded_channel();
            let mut config = temp.config();
            config.language = lang;
            let app = App::new(config, tx);
            let backend = TestBackend::new(80, 12);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| {
                    draw_instances(frame, frame.area(), &app);
                })
                .unwrap();
            let rendered = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<Vec<_>>()
                .join("");
            for header in [
                Dict::table_profile_col(lang),
                Dict::table_status(lang),
                "PID",
                Dict::table_loaded_models(lang),
            ] {
                assert!(
                    rendered.contains(header),
                    "заголовок «{header}» обрезан для {lang:?}: {rendered:?}"
                );
            }
        }
    }

    #[test]
    fn log_lines_are_colored_by_severity_and_kind() {
        assert_eq!(
            log_line_style("level=ERROR msg=\"failed to load\"").fg,
            Some(Color::Red)
        );
        assert_eq!(log_line_style("ERR something broke").fg, Some(Color::Red));
        assert_eq!(
            log_line_style("WARN slow inference").fg,
            Some(Color::Yellow)
        );
        assert_eq!(
            log_line_style("prompt processing completed, cached tokens=128").fg,
            Some(Color::LightCyan)
        );
        assert_eq!(
            log_line_style("[GIN] 2026/12/18 - 10:00:00 | 200 | GET /api/tags").fg,
            Some(Color::Gray)
        );
        assert_eq!(log_line_style("plain message").fg, Some(TEXT));
    }

    #[test]
    fn action_buttons_fit_both_languages() {
        for lang in [Language::En, Language::Ru] {
            let backend = TestBackend::new(80, 3);
            let mut terminal = Terminal::new(backend).unwrap();
            let mut buttons = Vec::new();
            terminal
                .draw(|frame| {
                    buttons = draw_actions(frame, frame.area(), lang);
                })
                .unwrap();
            let rendered = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<Vec<_>>()
                .join("");
            for (command, rect) in &buttons {
                let label = match command {
                    CommandButton::MonitorStart => Dict::action_start(lang),
                    CommandButton::MonitorStop => Dict::action_stop(lang),
                    CommandButton::MonitorRestart => Dict::action_restart(lang),
                    _ => unreachable!("только кнопки действий"),
                };
                let (_, caption) = split_key_label(label);
                assert!(
                    rendered.contains(caption),
                    "кнопка «{}» обрезана для {lang:?}: {rendered:?}",
                    caption
                );
                let cells = label.chars().count() as u16 + 2;
                assert!(
                    rect.width >= cells,
                    "ширина {} меньше подписи «{}» ({} ячеек)",
                    rect.width,
                    label.trim(),
                    cells
                );
            }
        }
    }
}
