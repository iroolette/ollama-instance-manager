//! Вкладка «Профили»: список профилей, параметры выбранного и модальные окна.
//!
//! Модуль только рисует состояние `App`; создание, изменение и удаление
//! выполняются в `app.rs`.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Clear, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::app::{
    App, ProfileDeleteConfirm, ProfileEditor, ProfileEditorMode, ProfileField, ProfileModal,
};
use crate::i18n::{Dict, Language};
use crate::profiles::InstanceProfile;
use crate::ui::theme::{self, ACCENT, ACCENT_BRIGHT, ERROR, MUTED, TEXT, WARN};
use crate::ui::widgets::{
    modal_block, panel_block, selected_row_style, table_header_style, TableRowsArea,
};

/// Ширина модального окна редактора.
const EDITOR_WIDTH: u16 = 82;
/// Ширина модального окна подтверждения удаления.
const DELETE_WIDTH: u16 = 56;

/// Кликабельные области вкладки «Профили», собранные при отрисовке.
pub struct ProfileRegions {
    /// Строки таблицы профилей.
    pub table: Option<TableRowsArea>,
    /// Область правой карточки параметров.
    pub details: Option<Rect>,
    /// Области полей правой карточки.
    pub fields: Vec<(ProfileField, Rect)>,
}

/// Отрисовать экран вкладки «Профили».
///
/// Возвращает область строк таблицы и кликабельные области правой панели.
pub fn draw(frame: &mut Frame, area: Rect, app: &App) -> ProfileRegions {
    let chunks = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);
    let table = draw_list(frame, chunks[0], app);
    let (details, fields) = draw_details(frame, chunks[1], app);
    ProfileRegions {
        table,
        details,
        fields,
    }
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
    let block = if app.profile_panel_focused {
        panel_block(Dict::profiles_header(lang))
    } else {
        theme::active_panel_block(Dict::profiles_header(lang))
    };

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
            Constraint::Length(3),
            Constraint::Length(5),
            Constraint::Length(8),
            Constraint::Length(8),
            Constraint::Length(5),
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

fn draw_details(frame: &mut Frame, area: Rect, app: &App) -> (Option<Rect>, Vec<(ProfileField, Rect)>) {
    let lang = app.config.language;
    let title = match lang {
        Language::En => "Profile parameters",
        Language::Ru => "Параметры профиля",
    };
    let block = if app.profile_panel_focused {
        theme::active_panel_block(title)
    } else {
        panel_block(title)
    };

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
        return (Some(area), Vec::new());
    };

    let inner = block.inner(area);
    let values = match &app.profile_inline {
        Some(editor) => editor.values.clone(),
        None => ProfileEditor::for_edit(profile).values,
    };
    let mut lines = Vec::with_capacity(ProfileField::ALL.len() + 4);
    let mut fields = Vec::new();

    for (index, field) in ProfileField::ALL.iter().enumerate() {
        let selected = app.profile_panel_focused && index == app.profile_field_index;
        let editing = selected && app.profile_editing;
        let raw = values.get(index).map(String::as_str).unwrap_or("");
        let has_value = !raw.trim().is_empty();

        let marker_style = if selected {
            Style::default()
                .fg(ACCENT_BRIGHT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(MUTED)
        };
        let value_style = if selected {
            Style::default()
                .fg(ACCENT_BRIGHT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(ACCENT)
        };

        let mut spans = vec![
            Span::styled(if selected { "▸ " } else { "  " }, marker_style),
            Span::styled(
                format!("{}: ", field.panel_key(lang)),
                Style::default().fg(MUTED),
            ),
        ];
        if editing {
            spans.push(Span::styled(format!("{raw}▏"), value_style));
        } else if has_value {
            spans.push(Span::styled(raw.to_string(), value_style));
        } else {
            spans.push(Span::styled("—", Style::default().fg(MUTED)));
        }
        lines.push(Line::from(spans));

        if (index as u16) < inner.height {
            fields.push((
                *field,
                Rect::new(inner.x, inner.y.saturating_add(index as u16), inner.width, 1),
            ));
        }
    }

    if let Some(error) = app
        .profile_inline
        .as_ref()
        .and_then(|editor| editor.error.as_deref())
    {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            error.to_string(),
            Style::default().fg(ERROR),
        )));
    } else if let Some(message) = &app.status_message {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(WARN),
        )));
    }

    let hint = match lang {
        Language::En => "↑/↓ — field · Enter — edit · ← — list",
        Language::Ru => "↑/↓ — поле · Enter — правка · ← — список",
    };
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        hint,
        Style::default().fg(MUTED),
    )));

    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(TEXT))
            .block(block),
        area,
    );
    (Some(area), fields)
}

fn draw_editor_modal(
    frame: &mut Frame,
    area: Rect,
    editor: &ProfileEditor,
    lang: Language,
) {
    let height = (ProfileField::ALL.len() as u16 + 6).min(area.height);
    let rect = centered_rect(area, EDITOR_WIDTH, height);
    frame.render_widget(Clear, rect);

    let title = match editor.mode {
        ProfileEditorMode::Create => Dict::new_profile(lang),
        ProfileEditorMode::Edit => Dict::edit_profile(lang),
    };
    let block = modal_block(title, theme::ACCENT);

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
                .fg(ACCENT_BRIGHT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!(
                "{} {}: {}",
                if focused { "▸" } else { " " },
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
    let rect = centered_rect(area, DELETE_WIDTH, 10.min(area.height));
    frame.render_widget(Clear, rect);

    let block = modal_block(Dict::delete_profile_title(lang), ERROR);

    let buttons = Line::from(vec![
        Span::raw("  "),
        theme::choice_badge(Dict::button_no(lang), !confirm.focus_yes, theme::ACCENT),
        Span::raw("   "),
        theme::choice_badge(Dict::button_yes(lang), confirm.focus_yes, ERROR),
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
