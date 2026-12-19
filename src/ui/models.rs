//! Вкладка «Модели»: список установленных моделей, место на диске и модальные окна.
//!
//! Модуль только рисует состояние `App`; скачивание, удаление и обновление
//! списка выполняются в `app.rs` и профильных модулях.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Clear, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::app::{App, ModelDeleteConfirm, ModelPullInput, ModelsDirInput, ModelsModal};
use crate::i18n::{Dict, Language};
use crate::models::{is_models_dir_writable, ModelsDirSource, ModelsDirStatus};
use crate::ollama::{ModelInfo, PullProgress};
use crate::ui::theme::{self, ACCENT, ACCENT_BRIGHT, ERROR, MUTED, OK, TEXT, WARN};
use crate::ui::widgets::{
    format_bytes, key_badge_span, modal_block, panel_block, selected_row_style,
    styled_usage_line, table_header_style, usage_bar, usage_bar_spans, TableRowsArea,
};

/// Ширина модального окна скачивания.
const PULL_WIDTH: u16 = 84;
/// Ширина модального окна подтверждения удаления.
const DELETE_WIDTH: u16 = 58;

/// Отрисовать экран вкладки «Модели».
///
/// Возвращает область строк таблицы моделей для обработки кликов мышью.
pub fn draw(frame: &mut Frame, area: Rect, app: &App) -> Option<TableRowsArea> {
    let chunks = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .split(area);
    draw_disk(frame, chunks[0], app);
    let rows = draw_list(frame, chunks[1], app);
    draw_footer(frame, chunks[2], app);
    rows
}

/// Отрисовать модальное окно вкладки «Модели» поверх остального интерфейса.
pub fn draw_modal(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    match &app.model_modal {
        Some(ModelsModal::Pull(input)) => draw_pull_modal(frame, area, input, app, lang),
        Some(ModelsModal::Delete(confirm)) => draw_delete_modal(frame, area, confirm, lang),
        Some(ModelsModal::ModelsDir(input)) => draw_models_dir_modal(frame, area, input, lang),
        None => {}
    }
}

fn draw_disk(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    let block = panel_block(Dict::disk_models(lang));
    let (models_dir, source) = app.models_dir_view();
    let source_label = match &source {
        ModelsDirSource::Config => Dict::models_dir_source_config(lang).to_string(),
        ModelsDirSource::ActiveProfile(name) => Dict::models_dir_source_profile(lang, name),
    };
    let writable = is_models_dir_writable(&models_dir);
    let writable_label = if writable {
        Dict::models_dir_writable(lang)
    } else {
        Dict::models_dir_not_writable(lang)
    };
    let writable_color = if writable { OK } else { ERROR };
    let mut lines = vec![Line::from(vec![
        Span::styled(
            Dict::models_dir(lang, &models_dir.display().to_string()),
            Style::default().fg(TEXT),
        ),
        Span::raw(" "),
        key_badge_span(&source_label, ACCENT),
        Span::raw(" "),
        key_badge_span(writable_label, writable_color),
        Span::styled(
            Dict::models_disk_change(lang),
            Style::default()
                .fg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
    ])];

    if let Some(disk) = &app.system.disk {
        let usage = disk.usage_percent();
        let free_percent = 100u16.saturating_sub(usage);
        lines.push(Line::from(Dict::models_disk_summary(
            lang,
            &format_bytes(disk.total_bytes, lang),
            &format_bytes(disk.available_bytes, lang),
            free_percent,
            &format_bytes(disk.used_bytes, lang),
            usage,
        )));
        let used_free = Dict::models_disk_used_free(lang, usage, free_percent);
        let mut scale = vec![
            Span::styled(
                format!("{} ", Dict::models_disk_scale(lang)),
                Style::default().fg(MUTED),
            ),
            Span::styled("[", Style::default().fg(TEXT)),
        ];
        scale.extend(usage_bar_spans(usage, 28));
        scale.push(Span::styled(
            format!("] {used_free}"),
            Style::default().fg(TEXT),
        ));
        lines.push(Line::from(scale));
    } else if let Some(error) = &app.system.disk_error {
        lines.push(Line::from(Span::styled(
            Dict::models_disk_error(lang, error),
            Style::default().fg(ERROR),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            Dict::models_disk_empty(lang),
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

fn draw_list(frame: &mut Frame, area: Rect, app: &App) -> Option<TableRowsArea> {
    let lang = app.config.language;
    let block = theme::active_panel_block(Dict::models_header(lang));

    if app.models.is_empty() {
        let lines = vec![
            Line::from(Dict::no_models(lang)),
            Line::from(Span::styled(
                Dict::no_models_hint(lang),
                Style::default().fg(MUTED),
            )),
        ];
        frame.render_widget(
            Paragraph::new(lines)
                .style(Style::default().fg(TEXT))
                .block(block),
            area,
        );
        return None;
    }

    let rows: Vec<Row> = app
        .models
        .iter()
        .enumerate()
        .map(|(index, model)| model_row(model, index == app.model_selected, lang))
        .collect();

    let header = Row::new(vec![
        Dict::table_profile(lang),
        Dict::table_size(lang),
        Dict::table_modified(lang),
    ])
    .style(table_header_style());
    // Заголовок состоит из одной строки (Row::height по умолчанию равен 1).
    let header_height = 1;
    let inner = block.inner(area);
    let table = Table::new(
        rows,
        [
            Constraint::Fill(1),
            Constraint::Length(14),
            Constraint::Length(20),
        ],
    )
    .header(header)
    .column_spacing(1)
    .style(Style::default().fg(TEXT))
    .block(block);
    let mut state = TableState::default()
        .with_offset(app.model_table_offset)
        .with_selected(Some(app.model_selected));
    frame.render_stateful_widget(table, area, &mut state);
    Some(TableRowsArea::new(
        inner,
        header_height,
        state.offset(),
        app.models.len(),
    ))
}

fn model_row(model: &ModelInfo, selected: bool, lang: Language) -> Row<'static> {
    let style = if selected {
        selected_row_style()
    } else {
        Style::default()
    };
    Row::new(vec![
        Cell::from(display_model_name(&model.name).to_string()),
        Cell::from(format_model_size(model.size, lang)),
        Cell::from(format_modified(model.modified_at.as_deref())),
    ])
    .style(style)
}

/// Имя модели для отображения: стандартные модели без префикса `library/`.
fn display_model_name(name: &str) -> &str {
    name.strip_prefix("library/").unwrap_or(name)
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    let line = if app.pull_in_progress {
        match &app.pull_progress {
            Some(progress) => progress_line(progress, 18, lang),
            None => Line::from(Span::styled(
                Dict::pull_model_progress(lang),
                Style::default().fg(WARN),
            )),
        }
    } else if let Some(message) = &app.status_message {
        Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        ))
    } else if let Some(model) = app.selected_model() {
        Line::from(Span::styled(
            Dict::selected_model(lang, display_model_name(&model.name)),
            Style::default().fg(MUTED),
        ))
    } else {
        Line::from("")
    };
    frame.render_widget(
        Paragraph::new(line).style(Style::default().fg(TEXT)),
        area,
    );
}

fn draw_pull_modal(
    frame: &mut Frame,
    area: Rect,
    input: &ModelPullInput,
    app: &App,
    lang: Language,
) {
    let rect = centered_rect(area, PULL_WIDTH, 10.min(area.height));
    frame.render_widget(Clear, rect);

    let block = modal_block(Dict::pull_model_title(lang), ACCENT);

    let cursor = if app.pull_in_progress { "" } else { "▏" };
    let input_style = if app.pull_in_progress {
        Style::default().fg(MUTED)
    } else {
        Style::default()
            .fg(ACCENT_BRIGHT)
            .add_modifier(Modifier::BOLD)
    };
    let mut lines = vec![
        Line::from(Dict::pull_model_prompt(lang)),
        Line::from(Span::styled(
            format!("▸ {}{cursor}", input.input),
            input_style,
        )),
        Line::from(""),
    ];

    if app.pull_in_progress {
        match &app.pull_progress {
            Some(progress) => lines.push(progress_line(progress, 30, lang)),
            None => lines.push(Line::from(Span::styled(
                Dict::pull_model_preparing(lang),
                Style::default().fg(WARN),
            ))),
        }
        lines.push(Line::from(Span::styled(
            Dict::pull_model_in_progress(lang),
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
                Dict::pull_model_info(lang),
                Style::default().fg(MUTED),
            )));
        }
        lines.push(Line::from(Span::styled(
            Dict::pull_model_hint(lang),
            Style::default().fg(MUTED),
        )));
    }

    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        rect,
    );
}

fn draw_delete_modal(
    frame: &mut Frame,
    area: Rect,
    confirm: &ModelDeleteConfirm,
    lang: Language,
) {
    let rect = centered_rect(area, DELETE_WIDTH, 10.min(area.height));
    frame.render_widget(Clear, rect);

    let block = modal_block(Dict::delete_model_title(lang), ERROR);

    let buttons = Line::from(vec![
        Span::raw("  "),
        theme::choice_badge(Dict::button_no(lang), !confirm.focus_yes, ACCENT),
        Span::raw("   "),
        theme::choice_badge(Dict::button_yes(lang), confirm.focus_yes, ERROR),
    ]);

    let lines = vec![
        Line::from(Dict::delete_model_confirm(lang, &confirm.name)),
        Line::from(Span::styled(
            Dict::delete_model_warning(lang),
            Style::default().fg(WARN),
        )),
        Line::from(""),
        buttons,
        Line::from(Span::styled(
            Dict::delete_model_hint(lang),
            Style::default().fg(MUTED),
        )),
    ];

    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        rect,
    );
}

fn draw_models_dir_modal(
    frame: &mut Frame,
    area: Rect,
    input: &ModelsDirInput,
    lang: Language,
) {
    let rect = centered_rect(area, 78, 10.min(area.height));
    frame.render_widget(Clear, rect);

    let block = modal_block(Dict::models_dir_title(lang), ACCENT);

    let cursor = "▏";
    let input_style = Style::default()
        .fg(ACCENT_BRIGHT)
        .add_modifier(Modifier::BOLD);

    let mut lines = vec![
        Line::from(Dict::models_dir_prompt(lang)),
        Line::from(Span::styled(
            format!("▸ {}{cursor}", input.input),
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
        let status_line = match &input.status {
            ModelsDirStatus::HasModels { count } => Line::from(Span::styled(
                Dict::models_dir_status_found(lang, *count),
                Style::default().fg(OK).add_modifier(Modifier::BOLD),
            )),
            ModelsDirStatus::Empty => Line::from(Span::styled(
                Dict::models_dir_status_empty(lang),
                Style::default().fg(WARN).add_modifier(Modifier::BOLD),
            )),
            ModelsDirStatus::Unchecked => Line::from(Span::styled(
                Dict::models_dir_status_unchecked(lang),
                Style::default().fg(MUTED),
            )),
        };
        lines.push(status_line);
    }
    lines.push(Line::from(Span::styled(
        Dict::models_dir_hint(lang),
        Style::default().fg(MUTED),
    )));

    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        rect,
    );
}

fn progress_line(progress: &PullProgress, bar_width: usize, lang: Language) -> Line<'static> {
    let percent = progress.percent();
    let status = if progress.status.trim().is_empty() {
        Dict::downloading_waiting(lang)
    } else {
        progress.status.as_str()
    };
    let bar = usage_bar(percent, bar_width);
    let mut text = Dict::downloading(lang, &progress.model, status, &bar, percent);
    if let (Some(done), Some(total)) = (progress.completed, progress.total) {
        if total > 0 {
            text.push_str(&format!(
                " {} / {}",
                format_bytes(done, lang),
                format_bytes(total, lang)
            ));
        }
    }
    styled_usage_line(text, bar_width, percent)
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

fn format_model_size(bytes: u64, lang: Language) -> String {
    if bytes == 0 {
        "—".to_string()
    } else {
        format_bytes(bytes, lang)
    }
}

fn format_modified(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "—".to_string();
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "—".to_string();
    }
    // Офлайн-сканирование хранит Unix-таймстемп в секундах.
    if trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        if let Ok(seconds) = trimmed.parse::<i64>() {
            return format_unix_utc(seconds);
        }
    }
    // ISO-строка Ollama: `2026-12-18T10:00:00Z` → `2026-12-18 10:00`.
    let compact = trimmed.trim_end_matches('Z').replacen('T', " ", 1);
    let short = compact.chars().take(16).collect::<String>();
    if short.is_empty() {
        "—".to_string()
    } else {
        short
    }
}

/// Перевести Unix-таймстемп (секунды) в UTC-дату `YYYY-MM-DD HH:MM`.
fn format_unix_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let hours = time / 3_600;
    let minutes = (time % 3_600) / 60;

    // Гражданский календарь из дней от 1970-01-01 (алгоритм Говарда Хиннанта).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!(
        "{year:04}-{month:02}-{day:02} {hours:02}:{minutes:02}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::TempDir;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use tokio::sync::mpsc;

    #[test]
    fn model_table_headers_fit_both_languages() {
        for lang in [Language::En, Language::Ru] {
            let temp = TempDir::new();
            let (tx, _rx) = mpsc::unbounded_channel();
            let mut config = temp.config();
            config.language = lang;
            let mut app = App::new(config, tx);
            app.models.push(ModelInfo {
                name: "qwen3:8b".to_string(),
                size: 2 * 1024 * 1024 * 1024,
                modified_at: Some("2026-12-18T10:00:00Z".to_string()),
                digest: None,
            });
            let backend = TestBackend::new(80, 12);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| {
                    draw_list(frame, frame.area(), &app);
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
                Dict::table_profile(lang),
                Dict::table_size(lang),
                Dict::table_modified(lang),
            ] {
                assert!(
                    rendered.contains(header),
                    "заголовок «{header}» обрезан для {lang:?}: {rendered:?}"
                );
            }
        }
    }

    #[test]
    fn model_size_and_date_are_formatted() {
        assert_eq!(format_model_size(0, Language::En), "—");
        assert_eq!(
            format_model_size(2 * 1024 * 1024 * 1024, Language::En),
            "2.0 GiB"
        );
        assert_eq!(
            format_model_size(2 * 1024 * 1024 * 1024, Language::Ru),
            "2.0 ГиБ"
        );
        assert_eq!(format_modified(None), "—");
        assert_eq!(
            format_modified(Some("2026-12-18T10:00:00Z")),
            "2026-12-18 10:00"
        );
        assert_eq!(format_modified(Some("0")), "1970-01-01 00:00");
        assert_eq!(
            format_modified(Some("1700000000")),
            "2023-11-14 22:13"
        );
    }

    #[test]
    fn standard_library_prefix_is_hidden_in_display_name() {
        assert_eq!(display_model_name("library/qwen3:8b"), "qwen3:8b");
        assert_eq!(display_model_name("myuser/mymodel:v1"), "myuser/mymodel:v1");
        assert_eq!(display_model_name("qwen3:8b"), "qwen3:8b");
    }
}
