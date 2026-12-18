//! Вкладка «Модели»: список установленных моделей, место на диске и модальные окна.
//!
//! Модуль только рисует состояние `App`; скачивание, удаление и обновление
//! списка выполняются в `app.rs` и профильных модулях.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table};
use ratatui::Frame;

use crate::app::{App, ModelDeleteConfirm, ModelPullInput, ModelsDirInput, ModelsModal};
use crate::ollama::{ModelInfo, PullProgress};
use crate::ui::widgets::{
    format_bytes, panel_block, selected_row_style, table_header_style, usage_bar, ACCENT, ERROR,
    MUTED, OK, WARN,
};

/// Ширина модального окна скачивания.
const PULL_WIDTH: u16 = 66;
/// Ширина модального окна подтверждения удаления.
const DELETE_WIDTH: u16 = 56;

/// Отрисовать экран вкладки «Модели».
pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .split(area);
    draw_disk(frame, chunks[0], app);
    draw_list(frame, chunks[1], app);
    draw_footer(frame, chunks[2], app);
}

/// Отрисовать модальное окно вкладки «Модели» поверх остального интерфейса.
pub fn draw_modal(frame: &mut Frame, area: Rect, app: &App) {
    match &app.model_modal {
        Some(ModelsModal::Pull(input)) => draw_pull_modal(frame, area, input, app),
        Some(ModelsModal::Delete(confirm)) => draw_delete_modal(frame, area, confirm),
        Some(ModelsModal::ModelsDir(input)) => draw_models_dir_modal(frame, area, input),
        None => {}
    }
}

fn draw_disk(frame: &mut Frame, area: Rect, app: &App) {
    let block = panel_block("Диск (OLLAMA_MODELS)");
    let mut lines = vec![Line::from(vec![
        Span::styled("Папка: ", Style::default().fg(MUTED)),
        Span::raw(app.config.models_dir.display().to_string()),
        Span::styled("  [m] — сменить", Style::default().fg(ACCENT)),
    ])];

    if let Some(disk) = &app.system.disk {
        let usage = disk.usage_percent();
        let free_percent = 100u16.saturating_sub(usage);
        lines.push(Line::from(format!(
            "Всего {} | Свободно {} ({}%) | Занято {} ({}%)",
            format_bytes(disk.total_bytes),
            format_bytes(disk.available_bytes),
            free_percent,
            format_bytes(disk.used_bytes),
            usage
        )));
        lines.push(Line::from(vec![
            Span::styled("Шкала ", Style::default().fg(MUTED)),
            Span::styled(
                format!("[{}]", usage_bar(usage, 28)),
                Style::default().fg(usage_color(usage)),
            ),
            Span::raw(format!(
                " занято {usage}% · свободно {free_percent}%"
            )),
        ]));
    } else if let Some(error) = &app.system.disk_error {
        lines.push(Line::from(Span::styled(
            format!("Нет данных о диске: {error}"),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "Нет данных о свободном месте.",
            Style::default().fg(MUTED),
        )));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_list(frame: &mut Frame, area: Rect, app: &App) {
    let block = panel_block("Модели: ↑/↓ — выбор, p — скачать, d/Delete — удалить, r — обновить");

    if app.models.is_empty() {
        let lines = vec![
            Line::from("Установленные модели не найдены."),
            Line::from(Span::styled(
                "Нажмите p, чтобы скачать модель, или r — обновить список.",
                Style::default().fg(MUTED),
            )),
        ];
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }

    let rows: Vec<Row> = app
        .models
        .iter()
        .enumerate()
        .map(|(index, model)| model_row(model, index == app.model_selected))
        .collect();

    let header = Row::new(vec!["Имя", "Размер", "Изменена"]).style(table_header_style());
    let table = Table::new(
        rows,
        [
            Constraint::Min(20),
            Constraint::Length(12),
            Constraint::Length(20),
        ],
    )
    .header(header)
    .column_spacing(1)
    .block(block);
    frame.render_widget(table, area);
}

fn model_row(model: &ModelInfo, selected: bool) -> Row<'static> {
    let style = if selected {
        selected_row_style()
    } else {
        Style::default()
    };
    Row::new(vec![
        Cell::from(model.name.clone()),
        Cell::from(format_model_size(model.size)),
        Cell::from(format_modified(model.modified_at.as_deref())),
    ])
    .style(style)
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let line = if app.pull_in_progress {
        match &app.pull_progress {
            Some(progress) => progress_line(progress, 18),
            None => Line::from(Span::styled(
                "Скачивание модели...",
                Style::default().fg(WARN),
            )),
        }
    } else if let Some(message) = &app.status_message {
        Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        ))
    } else if let Some(model) = app.selected_model() {
        Line::from(vec![
            Span::styled("Выбрано: ", Style::default().fg(MUTED)),
            Span::raw(model.name.clone()),
        ])
    } else {
        Line::from("")
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn draw_pull_modal(frame: &mut Frame, area: Rect, input: &ModelPullInput, app: &App) {
    let rect = centered_rect(area, PULL_WIDTH, 9.min(area.height));
    frame.render_widget(Clear, rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Скачивание модели ")
        .border_style(Style::default().fg(WARN))
        .title_style(
            Style::default()
                .fg(WARN)
                .add_modifier(Modifier::BOLD),
        );

    let cursor = if app.pull_in_progress { "" } else { "▏" };
    let input_style = if app.pull_in_progress {
        Style::default().fg(MUTED)
    } else {
        Style::default()
            .fg(WARN)
            .add_modifier(Modifier::BOLD)
    };
    let mut lines = vec![
        Line::from("Введите имя модели (например, qwen3:8b):"),
        Line::from(Span::styled(
            format!(" ▶ {}{cursor}", input.input),
            input_style,
        )),
        Line::from(""),
    ];

    if app.pull_in_progress {
        match &app.pull_progress {
            Some(progress) => lines.push(progress_line(progress, 30)),
            None => lines.push(Line::from(Span::styled(
                "Подготовка...",
                Style::default().fg(WARN),
            ))),
        }
        lines.push(Line::from(Span::styled(
            "Идёт скачивание; Esc — скрыть окно (загрузка продолжится).",
            Style::default().fg(MUTED),
        )));
    } else {
        if let Some(error) = &input.error {
            lines.push(Line::from(Span::styled(
                error.clone(),
                Style::default().fg(ERROR),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                "При отсутствии запущенных инстансов будет поднят временный CPU-инстанс.",
                Style::default().fg(MUTED),
            )));
        }
        lines.push(Line::from(Span::styled(
            "Enter — скачать · Esc — отмена",
            Style::default().fg(MUTED),
        )));
    }

    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn draw_delete_modal(frame: &mut Frame, area: Rect, confirm: &ModelDeleteConfirm) {
    let rect = centered_rect(area, DELETE_WIDTH, 8.min(area.height));
    frame.render_widget(Clear, rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Удаление модели ")
        .border_style(Style::default().fg(ERROR))
        .title_style(
            Style::default()
                .fg(ERROR)
                .add_modifier(Modifier::BOLD),
        );

    let buttons = Line::from(vec![
        Span::raw("  "),
        button_span(" Нет ", !confirm.focus_yes),
        Span::raw("   "),
        button_span(" Да ", confirm.focus_yes),
    ]);

    let lines = vec![
        Line::from(format!("Удалить модель \"{}\"?", confirm.name)),
        Line::from("Модель будет удалена из OLLAMA_MODELS."),
        Line::from(""),
        buttons,
        Line::from(Span::styled(
            "y/Enter — удалить · n/Esc — отмена",
            Style::default().fg(MUTED),
        )),
    ];

    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn draw_models_dir_modal(frame: &mut Frame, area: Rect, input: &ModelsDirInput) {
    let rect = centered_rect(area, 66, 8.min(area.height));
    frame.render_widget(Clear, rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Сменить папку моделей ")
        .border_style(Style::default().fg(WARN))
        .title_style(
            Style::default()
                .fg(WARN)
                .add_modifier(Modifier::BOLD),
        );

    let cursor = "▏";
    let input_style = Style::default()
        .fg(WARN)
        .add_modifier(Modifier::BOLD);

    let mut lines = vec![
        Line::from("Введите путь к общей папке моделей:"),
        Line::from(Span::styled(
            format!(" ▶ {}{cursor}", input.input),
            input_style,
        )),
        Line::from(""),
    ];

    if let Some(error) = &input.error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "Enter — применить · Esc — отмена",
            Style::default().fg(MUTED),
        )));
    }

    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn button_span(label: &'static str, focused: bool) -> Span<'static> {
    let style = if focused {
        Style::default()
            .fg(Color::Black)
            .bg(WARN)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(MUTED)
    };
    Span::styled(label, style)
}

fn progress_line(progress: &PullProgress, bar_width: usize) -> Line<'static> {
    let percent = progress.percent();
    let status = if progress.status.trim().is_empty() {
        "ожидание..."
    } else {
        progress.status.as_str()
    };
    let mut spans = vec![
        Span::styled(
            "Скачивание ",
            Style::default()
                .fg(WARN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(progress.model.clone()),
        Span::raw(format!(": {status} [")),
        Span::styled(
            usage_bar(percent, bar_width),
            Style::default().fg(ACCENT),
        ),
        Span::raw(format!("] {percent}%")),
    ];
    if let (Some(done), Some(total)) = (progress.completed, progress.total) {
        if total > 0 {
            spans.push(Span::raw(format!(
                " {} / {}",
                format_bytes(done),
                format_bytes(total)
            )));
        }
    }
    Line::from(spans)
}

fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn format_model_size(bytes: u64) -> String {
    if bytes == 0 {
        "—".to_string()
    } else {
        format_bytes(bytes)
    }
}

fn format_modified(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "—".to_string();
    };
    let compact = value
        .trim_end_matches('Z')
        .replacen('T', " ", 1)
        .chars()
        .take(19)
        .collect::<String>();
    if compact.is_empty() {
        "—".to_string()
    } else {
        compact
    }
}

fn usage_color(percent: u16) -> Color {
    if percent >= 90 {
        ERROR
    } else if percent >= 75 {
        WARN
    } else {
        OK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_size_and_date_are_formatted() {
        assert_eq!(format_model_size(0), "—");
        assert_eq!(format_model_size(2 * 1024 * 1024 * 1024), "2.0 ГиБ");
        assert_eq!(format_modified(None), "—");
        assert_eq!(
            format_modified(Some("2026-12-18T10:00:00Z")),
            "2026-12-18 10:00:00"
        );
    }
}
