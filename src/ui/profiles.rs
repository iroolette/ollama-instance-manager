//! Вкладка «Профили»: список профилей, параметры выбранного и модальные окна.
//!
//! Модуль только рисует состояние `App`; создание, изменение и удаление
//! выполняются в `app.rs`.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Clear, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::app::{
    App, ProfileDeleteConfirm, ProfileEditor, ProfileEditorMode, ProfileField, ProfileModal,
};
use crate::i18n::{Dict, Language};
use crate::profiles::InstanceProfile;
use crate::ui::widgets::{
    modal_block, panel_block, selected_row_style, table_header_style, TableRowsArea, ERROR, MUTED,
    TEXT, WARN,
};

/// Ширина модального окна редактора.
const EDITOR_WIDTH: u16 = 82;
/// Ширина модального окна подтверждения удаления.
const DELETE_WIDTH: u16 = 56;

/// Отрисовать экран вкладки «Профили».
///
/// Возвращает область строк таблицы профилей для обработки кликов мышью.
pub fn draw(frame: &mut Frame, area: Rect, app: &App) -> Option<TableRowsArea> {
    let chunks = Layout::vertical([Constraint::Min(4), Constraint::Length(9)]).split(area);
    let rows = draw_list(frame, chunks[0], app);
    draw_details(frame, chunks[1], app);
    rows
}

/// Отрисовать модальное окно вкладки «Профили» поверх остального интерфейса.
pub fn draw_modal(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    match &app.profile_modal {
        Some(ProfileModal::Editor(editor)) => draw_editor_modal(frame, area, editor, lang),
        Some(ProfileModal::Delete(confirm)) => draw_delete_modal(frame, area, confirm, lang),
        None => {}
    }
}

fn draw_list(frame: &mut Frame, area: Rect, app: &App) -> Option<TableRowsArea> {
    let lang = app.config.language;
    let block = panel_block(Dict::profiles_header(lang));

    let names = app.profile_names();
    if names.is_empty() {
        let paragraph = Paragraph::new(vec![
            Line::from(Dict::no_profiles(lang)),
            Line::from(Span::styled(
                Dict::no_profiles_hint(lang),
                Style::default().fg(MUTED),
            )),
        ])
        .style(Style::default().fg(TEXT))
        .block(block);
        frame.render_widget(paragraph, area);
        return None;
    }

    let rows: Vec<Row> = names
        .iter()
        .enumerate()
        .filter_map(|(index, name)| {
            let profile = app.profiles.get(name)?;
            let selected = index == app.profile_selected;
            let style = if selected {
                selected_row_style()
            } else {
                Style::default()
            };
            Some(
                Row::new(vec![
                    Cell::from(profile.name.clone()),
                    Cell::from(gpu_label(profile)),
                    Cell::from(profile.port.to_string()),
                    Cell::from(optional_u32(profile.context_length)),
                    Cell::from(kv_label(profile)),
                    Cell::from(optional_bool(profile.flash_attention)),
                ])
                .style(style),
            )
        })
        .collect();

    let header = Row::new(vec![
        Dict::table_profile(lang),
        "GPU",
        Dict::table_port(lang),
        Dict::table_context(lang),
        Dict::table_kv_cache(lang),
        Dict::table_flash(lang),
    ])
    .style(table_header_style());
    // Заголовок состоит из одной строки (Row::height по умолчанию равен 1).
    let header_height = 1;
    let inner = block.inner(area);

    let table = Table::new(
        rows,
        [
            Constraint::Fill(1),
            Constraint::Length(5),
            Constraint::Length(6),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(7),
        ],
    )
    .header(header)
    .column_spacing(1)
    .style(Style::default().fg(TEXT))
    .block(block);

    let mut state = TableState::default()
        .with_offset(app.profile_table_offset)
        .with_selected(Some(app.profile_selected));
    frame.render_stateful_widget(table, area, &mut state);
    Some(TableRowsArea::new(
        inner,
        header_height,
        state.offset(),
        names.len(),
    ))
}

fn draw_details(frame: &mut Frame, area: Rect, app: &App) {
    let lang = app.config.language;
    let block = panel_block(Dict::selected_profile_details(lang));

    let Some(profile) = app.selected_profile() else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                Dict::no_profile_selected(lang),
                Style::default().fg(MUTED),
            ))
            .style(Style::default().fg(TEXT))
            .block(block),
            area,
        );
        return;
    };

    let kv = profile
        .kv_cache_type
        .map(|value| value.as_env_value())
        .unwrap_or("—");
    let mut lines = vec![
        Line::from(Dict::profile_name_gpu(
            lang,
            &profile.name,
            &gpu_label(profile),
        )),
        Line::from(format!("OLLAMA_HOST: {}", profile.ollama_host())),
        Line::from(format!("OLLAMA_MODELS: {}", profile.models_dir.display())),
        Line::from(format!(
            "OLLAMA_KV_CACHE_TYPE: {kv} | OLLAMA_FLASH_ATTENTION: {} | OLLAMA_CONTEXT_LENGTH: {}",
            optional_bool(profile.flash_attention),
            optional_u32(profile.context_length)
        )),
        Line::from(format!(
            "OLLAMA_NUM_PARALLEL: {} | OLLAMA_MAX_LOADED_MODELS: {} | OLLAMA_KEEP_ALIVE: {}",
            optional_u32(profile.num_parallel),
            optional_u32(profile.max_loaded_models),
            profile.keep_alive.as_deref().unwrap_or("—")
        )),
        Line::from(Dict::profile_extra_args(
            lang,
            &if profile.extra_args.is_empty() {
                "—".to_string()
            } else {
                profile.extra_args.join(" ")
            },
        )),
    ];
    if let Some(message) = &app.status_message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        )));
    }

    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
}

fn draw_editor_modal(
    frame: &mut Frame,
    area: Rect,
    editor: &ProfileEditor,
    lang: Language,
) {
    let height = (ProfileField::ALL.len() as u16 + 4).min(area.height);
    let rect = centered_rect(area, EDITOR_WIDTH, height);
    frame.render_widget(Clear, rect);

    let title = match editor.mode {
        ProfileEditorMode::Create => Dict::new_profile(lang),
        ProfileEditorMode::Edit => Dict::edit_profile(lang),
    };
    let block = modal_block(title, crate::ui::widgets::ACCENT);

    let mut lines = Vec::with_capacity(ProfileField::ALL.len() + 2);
    for field in ProfileField::ALL {
        let focused = field == editor.focused_field();
        let value = editor.value(field);
        let shown = if value.is_empty() {
            if focused {
                "▏".to_string()
            } else {
                "—".to_string()
            }
        } else if focused {
            format!("{value}▏")
        } else {
            value.to_string()
        };
        let style = if focused {
            Style::default()
                .fg(WARN)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!(
                "{} {}: {}",
                if focused { "▶" } else { " " },
                field.label(lang),
                shown
            ),
            style,
        )));
    }

    if let Some(error) = &editor.error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(ERROR),
        )));
    }

    lines.push(Line::from(Span::styled(
        Dict::editor_hint(lang),
        Style::default().fg(MUTED),
    )));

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
    confirm: &ProfileDeleteConfirm,
    lang: Language,
) {
    let rect = centered_rect(area, DELETE_WIDTH, 8.min(area.height));
    frame.render_widget(Clear, rect);

    let block = modal_block(Dict::delete_profile_title(lang), ERROR);

    let buttons = Line::from(vec![
        Span::raw("  "),
        button_span(Dict::button_no(lang), !confirm.focus_yes),
        Span::raw("   "),
        button_span(Dict::button_yes(lang), confirm.focus_yes),
    ]);

    let lines = vec![
        Line::from(Dict::delete_profile_confirm(lang, &confirm.name)),
        Line::from(Span::styled(
            Dict::delete_profile_warning(lang),
            Style::default().fg(WARN),
        )),
        Line::from(""),
        buttons,
        Line::from(Span::styled(
            Dict::delete_profile_hint(lang),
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

fn gpu_label(profile: &InstanceProfile) -> String {
    match profile.gpu_index {
        Some(index) => index.to_string(),
        None => "CPU".to_string(),
    }
}

fn optional_u32(value: Option<u32>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn optional_bool(value: Option<bool>) -> String {
    value
        .map(|value| if value { "true" } else { "false" }.to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn kv_label(profile: &InstanceProfile) -> String {
    profile
        .kv_cache_type
        .map(|value| value.as_env_value().to_string())
        .unwrap_or_else(|| "—".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::TempDir;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use tokio::sync::mpsc;

    #[test]
    fn optional_values_render_context_and_empty_marker() {
        assert_eq!(optional_u32(Some(8192)), "8192");
        assert_eq!(optional_u32(None), "—");
        assert_eq!(optional_bool(Some(true)), "true");
        assert_eq!(optional_bool(None), "—");
    }

    #[test]
    fn profile_table_headers_fit_both_languages() {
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
                "GPU",
                Dict::table_port(lang),
                Dict::table_context(lang),
                Dict::table_kv_cache(lang),
                Dict::table_flash(lang),
            ] {
                assert!(
                    rendered.contains(header),
                    "заголовок «{header}» обрезан для {lang:?}: {rendered:?}"
                );
            }
        }
    }
}
