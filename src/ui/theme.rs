//! Единая тема TUI: холодный кибер-минимализм.
//!
//! Здесь собраны палитра, стили и хелперы блоков, чтобы все экраны и
//! модальные окна выглядели согласованно. Модуль не содержит бизнес-логики.

use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Padding};

/// Основной акцент: активные вкладки, клавиши действий и рамки фокуса.
pub const ACCENT: Color = Color::Cyan;
/// Яркий акцент для активного поля ввода и выбранных элементов.
pub const ACCENT_BRIGHT: Color = Color::LightCyan;
/// Вторичный акцент для неактивных клавиш и вспомогательных подписей.
pub const ACCENT_SECONDARY: Color = Color::LightBlue;
/// Приглушённая рамка неактивных блоков.
pub const BORDER: Color = Color::Indexed(240);
/// Рамка активного блока или модального окна.
pub const BORDER_ACTIVE: Color = Color::Cyan;
/// Основной цвет текста.
pub const TEXT: Color = Color::White;
/// Подписи, подсказки и неактивные элементы.
pub const MUTED: Color = Color::Gray;
/// Мягкий фон выделенной строки таблицы.
pub const SELECTION_BG: Color = Color::Indexed(236);
/// Успех, запущенный инстанс, свободный ресурс.
pub const OK: Color = Color::Green;
/// Предупреждение, запуск, средняя нагрузка.
pub const WARN: Color = Color::Yellow;
/// Ошибка, занятый ресурс, высокая нагрузка.
pub const ERROR: Color = Color::Red;

/// Базовый стиль основного текста.
pub fn text_style() -> Style {
    Style::default().fg(TEXT)
}

/// Стиль приглушённых подписей и подсказок.
pub fn muted_style() -> Style {
    Style::default().fg(MUTED)
}

/// Стиль акцентного текста.
pub fn accent_style() -> Style {
    Style::default()
        .fg(ACCENT)
        .add_modifier(Modifier::BOLD)
}

/// Стандартная карточка со скруглёнными углами и внутренними отступами.
pub fn panel_block(title: impl Into<String>) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(format!(" {} ", title.into().trim()))
        .border_style(Style::default().fg(BORDER))
        .title_style(accent_style())
        .padding(Padding::horizontal(1))
}

/// Активная карточка: та же геометрия, но с циановой рамкой.
pub fn active_panel_block(title: impl Into<String>) -> Block<'static> {
    panel_block(title).border_style(Style::default().fg(BORDER_ACTIVE))
}

/// Модальное окно: скруглённая акцентная рамка, `Clear` выполняется вызывающим.
pub fn modal_block(title: impl Into<String>, accent: Color) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(format!(" {} ", title.into().trim()))
        .title_alignment(ratatui::layout::Alignment::Center)
        .border_style(
            Style::default()
                .fg(accent)
                .add_modifier(Modifier::BOLD),
        )
        .title_style(
            Style::default()
                .fg(accent)
                .add_modifier(Modifier::BOLD),
        )
        .padding(Padding::new(2, 2, 1, 1))
}

/// Бейдж действия вида `[s] Запустить`: цветная клавиша и светлая подпись.
pub fn action_badge_line(key: &str, caption: &str, key_color: Color) -> ratatui::text::Line<'static> {
    let mut spans = vec![ratatui::text::Span::styled(
        format!("[{key}]"),
        Style::default()
            .fg(key_color)
            .add_modifier(Modifier::BOLD),
    )];
    if !caption.is_empty() {
        spans.push(ratatui::text::Span::styled(
            format!(" {caption}"),
            Style::default().fg(TEXT),
        ));
    }
    ratatui::text::Line::from(spans)
}

/// Бейдж выбора в диалоге подтверждения: `[ Да ]` / `[ Нет ]`.
pub fn choice_badge(label: &str, focused: bool, accent: Color) -> ratatui::text::Span<'static> {
    let style = if focused {
        Style::default()
            .fg(accent)
            .add_modifier(Modifier::BOLD)
    } else {
        muted_style()
    };
    ratatui::text::Span::styled(format!("[ {} ]", label.trim()), style)
}
