//! Вкладка «Профили»: список профилей, параметры выбранного и модальные окна.
//!
//! Модуль только рисует состояние `App`; создание, изменение и удаление
//! выполняются в `app.rs`.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table};
use ratatui::Frame;

use crate::app::{
    App, ProfileDeleteConfirm, ProfileEditor, ProfileEditorMode, ProfileField, ProfileModal,
};
use crate::profiles::InstanceProfile;

/// Ширина модального окна редактора.
const EDITOR_WIDTH: u16 = 78;
/// Ширина модального окна подтверждения удаления.
const DELETE_WIDTH: u16 = 54;

/// Отрисовать экран вкладки «Профили».
pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::vertical([Constraint::Min(4), Constraint::Length(9)]).split(area);
    draw_list(frame, chunks[0], app);
    draw_details(frame, chunks[1], app);
}

/// Отрисовать модальное окно вкладки «Профили» поверх остального интерфейса.
pub fn draw_modal(frame: &mut Frame, area: Rect, app: &App) {
    match &app.profile_modal {
        Some(ProfileModal::Editor(editor)) => draw_editor_modal(frame, area, editor),
        Some(ProfileModal::Delete(confirm)) => draw_delete_modal(frame, area, confirm),
        None => {}
    }
}

fn draw_list(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Профили: ↑/↓ — выбор, n — новый, e/Enter — изменить, d/Delete — удалить ")
        .border_style(Style::default().fg(Color::DarkGray));

    let names = app.profile_names();
    if names.is_empty() {
        let paragraph = Paragraph::new(vec![
            Line::from("Профили не настроены."),
            Line::from("Нажмите n, чтобы создать первый профиль."),
        ])
        .block(block);
        frame.render_widget(paragraph, area);
        return;
    }

    let rows: Vec<Row> = names
        .iter()
        .enumerate()
        .filter_map(|(index, name)| {
            let profile = app.profiles.get(name)?;
            let selected = index == app.profile_selected;
            let style = if selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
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

    let header = Row::new(vec!["Имя", "GPU", "Порт", "Контекст", "KV-кэш", "Flash"]).style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    );

    let table = Table::new(
        rows,
        [
            Constraint::Min(12),
            Constraint::Length(6),
            Constraint::Length(6),
            Constraint::Length(9),
            Constraint::Length(8),
            Constraint::Length(6),
        ],
    )
    .header(header)
    .column_spacing(1)
    .block(block);

    frame.render_widget(table, area);
}

fn draw_details(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Параметры выбранного профиля ")
        .border_style(Style::default().fg(Color::DarkGray));

    let Some(profile) = app.selected_profile() else {
        frame.render_widget(Paragraph::new("Профиль не выбран.").block(block), area);
        return;
    };

    let kv = profile
        .kv_cache_type
        .map(|value| value.as_env_value())
        .unwrap_or("—");
    let mut lines = vec![
        Line::from(format!(
            "Имя: {} | GPU (CUDA_VISIBLE_DEVICES): {}",
            profile.name,
            gpu_label(profile)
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
        Line::from(format!(
            "Доп. аргументы: {}",
            if profile.extra_args.is_empty() {
                "—".to_string()
            } else {
                profile.extra_args.join(" ")
            }
        )),
    ];
    if let Some(message) = &app.status_message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(Color::Yellow),
        )));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_editor_modal(frame: &mut Frame, area: Rect, editor: &ProfileEditor) {
    let height = (ProfileField::ALL.len() as u16 + 4).min(area.height);
    let rect = centered_rect(area, EDITOR_WIDTH, height);
    frame.render_widget(Clear, rect);

    let title = match editor.mode {
        ProfileEditorMode::Create => " Новый профиль ",
        ProfileEditorMode::Edit => " Редактирование профиля ",
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::Yellow));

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
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!(
                "{} {}: {}",
                if focused { "▶" } else { " " },
                field.label(),
                shown
            ),
            style,
        )));
    }

    if let Some(error) = &editor.error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(Color::Red),
        )));
    }

    lines.push(Line::from(Span::styled(
        "Enter — сохранить · Esc — отмена · Tab/↑↓ — поле",
        Style::default().fg(Color::DarkGray),
    )));

    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn draw_delete_modal(frame: &mut Frame, area: Rect, confirm: &ProfileDeleteConfirm) {
    let rect = centered_rect(area, DELETE_WIDTH, 8.min(area.height));
    frame.render_widget(Clear, rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Удаление профиля ")
        .border_style(Style::default().fg(Color::Red));

    let buttons = Line::from(vec![
        Span::raw("  "),
        button_span(" Нет ", !confirm.focus_yes),
        Span::raw("   "),
        button_span(" Да ", confirm.focus_yes),
    ]);

    let lines = vec![
        Line::from(format!("Удалить профиль \"{}\"?", confirm.name)),
        Line::from("Файл profiles.toml будет обновлён."),
        Line::from(""),
        buttons,
        Line::from(Span::styled(
            "y/Enter — удалить · n/Esc — отмена",
            Style::default().fg(Color::DarkGray),
        )),
    ];

    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

fn button_span(label: &'static str, focused: bool) -> Span<'static> {
    let style = if focused {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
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
