//! Общие виджеты TUI: верхняя панель вкладок, нижняя панель команд, заглушки.
//!
//! Модуль не содержит бизнес-логики: только отрисовка и возврат `Rect`
//! кликабельных областей для обработки мышью в `app.rs`.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::app::Tab;
use crate::i18n::Language;

/// Акцентный цвет заголовков и выбранных элементов (htop/btop-палитра).
pub const ACCENT: Color = Color::Cyan;
/// Цвет предупреждений и подсказок.
pub const WARN: Color = Color::Yellow;
/// Цвет ошибок.
pub const ERROR: Color = Color::Red;
/// Цвет успешных состояний.
pub const OK: Color = Color::Green;
/// Контрастный цвет неактивных подписей и рамок.
pub const MUTED: Color = Color::Gray;

/// Единая рамка панели с заголовком в стиле htop/btop.
pub fn panel_block(title: impl Into<String>) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", title.into()))
        .border_style(Style::default().fg(MUTED))
        .title_style(
            Style::default()
                .fg(ACCENT)
                .add_modifier(Modifier::BOLD),
        )
}

/// Стиль выбранной строки таблицы или списка.
pub fn selected_row_style() -> Style {
    Style::default()
        .fg(Color::Black)
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD)
}

/// Стиль заголовка таблицы.
pub fn table_header_style() -> Style {
    Style::default()
        .fg(ACCENT)
        .add_modifier(Modifier::BOLD)
}

/// Действие, привязанное к кликабельной области интерфейса.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandButton {
    /// Переключить вкладку.
    Tab(Tab),
    /// Завершить работу приложения.
    Quit,
    /// Запустить выбранный инстанс на вкладке «Монитор».
    MonitorStart,
    /// Остановить выбранный инстанс на вкладке «Монитор».
    MonitorStop,
    /// Перезапустить выбранный инстанс на вкладке «Монитор».
    MonitorRestart,
}

/// Координаты кликабельных областей, собранные при последней отрисовке.
#[derive(Debug, Clone, Default)]
pub struct UiLayout {
    /// Области вкладок верхней панели.
    pub tab_buttons: Vec<(Tab, Rect)>,
    /// Области кнопок нижней панели команд.
    pub command_buttons: Vec<(CommandButton, Rect)>,
}

impl UiLayout {
    /// Найти действие по координатам терминала (column, row).
    pub fn hit(&self, column: u16, row: u16) -> Option<CommandButton> {
        for (button, rect) in &self.command_buttons {
            if rect_contains(*rect, column, row) {
                return Some(*button);
            }
        }
        for (tab, rect) in &self.tab_buttons {
            if rect_contains(*rect, column, row) {
                return Some(CommandButton::Tab(*tab));
            }
        }
        None
    }
}

fn rect_contains(rect: Rect, column: u16, row: u16) -> bool {
    column >= rect.x
        && column < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

/// Отрисовать верхнюю панель вкладок и вернуть их кликабельные области.
pub fn draw_tabs(frame: &mut Frame, area: Rect, active: Tab, lang: Language) -> Vec<(Tab, Rect)> {
    let constraints = [Constraint::Ratio(1, 4); 4];
    let chunks = Layout::horizontal(constraints).spacing(1).split(area);

    Tab::ALL
        .iter()
        .enumerate()
        .map(|(idx, tab)| {
            let rect = chunks[idx];
            let label = format!(" {}:{} ", tab.number(), tab.title(lang));
            let style = if *tab == active {
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White).bg(Color::Blue)
            };
            let block = Block::default().borders(Borders::ALL).border_style(style);
            let paragraph = Paragraph::new(Line::from(label))
                .style(style)
                .alignment(ratatui::layout::Alignment::Center)
                .block(block);
            frame.render_widget(paragraph, rect);
            (*tab, rect)
        })
        .collect()
}

/// Отрисовать нижнюю панель кликабельных команд в стиле htop.
pub fn draw_command_bar(frame: &mut Frame, area: Rect, active: Tab, lang: Language) -> Vec<(CommandButton, Rect)> {
    let constraints = [Constraint::Ratio(1, 5); 5];
    let chunks = Layout::horizontal(constraints).split(area);

    let mut buttons = Vec::with_capacity(5);

    for (idx, tab) in Tab::ALL.iter().enumerate() {
        let rect = chunks[idx];
        let label = format!("F{}/{} {}", tab.number(), tab.number(), tab.title(lang));
        let style = if *tab == active {
            Style::default()
                .fg(Color::Black)
                .bg(WARN)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Black)
                .bg(MUTED)
                .add_modifier(Modifier::BOLD)
        };
        let paragraph = Paragraph::new(Line::from(format!(" {label} ")))
            .style(style)
            .alignment(ratatui::layout::Alignment::Center);
        frame.render_widget(paragraph, rect);
        buttons.push((CommandButton::Tab(*tab), rect));
    }

    let quit_rect = chunks[4];
    let quit_style = Style::default()
        .fg(Color::White)
        .bg(ERROR)
        .add_modifier(Modifier::BOLD);
    let quit = Paragraph::new(Line::from(" q Выход "))
        .style(quit_style)
        .alignment(ratatui::layout::Alignment::Center);
    frame.render_widget(quit, quit_rect);
    buttons.push((CommandButton::Quit, quit_rect));

    buttons
}

/// Отрисовать экран-заглушку с рамкой и текстом.
pub fn draw_placeholder(frame: &mut Frame, area: Rect, title: &str, lines: &[String]) {
    let block = panel_block(title);
    let text: Vec<Line> = lines.iter().map(|line| Line::from(line.as_str())).collect();
    let paragraph = Paragraph::new(text).block(block);
    frame.render_widget(paragraph, area);
}

/// Текстовая шкала заполнения (0..=100%) шириной `width` символов.
pub fn usage_bar(percent: u16, width: usize) -> String {
    let percent = percent.min(100);
    let filled = (percent as usize * width) / 100;
    let empty = width.saturating_sub(filled);
    format!("{}{}", "█".repeat(filled), "░".repeat(empty))
}

/// Отформатировать необязательный процент; `None` → `н/д`.
pub fn format_percent(value: Option<u32>) -> String {
    value
        .map(|v| format!("{}%", v.min(100)))
        .unwrap_or_else(|| "н/д".to_string())
}

/// Отформатировать необязательную температуру; `None` → `н/д`.
pub fn format_temperature(value: Option<u32>) -> String {
    value
        .map(|v| format!("{v}°C"))
        .unwrap_or_else(|| "н/д".to_string())
}

/// Отформатировать объём в МиБ: до 1 ГиБ — в МиБ, иначе в ГиБ.
pub fn format_mib(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} ГиБ", mb as f64 / 1024.0)
    } else {
        format!("{mb} МиБ")
    }
}

/// Отформатировать объём в байтах, используя МиБ/ГиБ.
pub fn format_bytes(bytes: u64) -> String {
    format_mib(bytes / (1024 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_bar_handles_bounds_and_midpoint() {
        assert_eq!(usage_bar(0, 10), "░".repeat(10));
        assert_eq!(usage_bar(100, 10), "█".repeat(10));
        assert_eq!(
            usage_bar(50, 10),
            format!("{}{}", "█".repeat(5), "░".repeat(5))
        );
        assert_eq!(usage_bar(150, 10), "█".repeat(10));
    }

    #[test]
    fn optional_metric_formatting_handles_missing_values() {
        assert_eq!(format_percent(None), "н/д");
        assert_eq!(format_percent(Some(42)), "42%");
        assert_eq!(format_percent(Some(120)), "100%");
        assert_eq!(format_temperature(None), "н/д");
        assert_eq!(format_temperature(Some(61)), "61°C");
    }

    #[test]
    fn byte_formatting_switches_between_mib_and_gib() {
        assert_eq!(format_mib(512), "512 МиБ");
        assert_eq!(format_mib(2048), "2.0 ГиБ");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 ГиБ");
    }

    #[test]
    fn layout_hit_finds_tab_quit_and_empty_area() {
        let layout = UiLayout {
            tab_buttons: vec![(Tab::Profiles, Rect::new(10, 0, 20, 3))],
            command_buttons: vec![(CommandButton::Quit, Rect::new(80, 23, 10, 1))],
        };

        assert_eq!(layout.hit(15, 1), Some(CommandButton::Tab(Tab::Profiles)));
        assert_eq!(layout.hit(85, 23), Some(CommandButton::Quit));
        assert_eq!(layout.hit(5, 5), None);
        // Правая/нижняя границы не включены в область.
        assert_eq!(layout.hit(30, 0), None);
        assert_eq!(layout.hit(80, 24), None);
    }
}
