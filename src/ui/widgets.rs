//! Общие виджеты TUI: верхняя панель вкладок, нижняя панель команд, заглушки.
//!
//! Модуль не содержит бизнес-логики: только отрисовка и возврат `Rect`
//! кликабельных областей для обработки мышью в `app.rs`.

use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};
use ratatui::Frame;

use crate::app::Tab;
use crate::i18n::{Dict, Language};

/// Основной цвет текста.
pub const TEXT: Color = Color::White;
/// Акцентный цвет заголовков и выбранных элементов (htop/btop-палитра).
pub const ACCENT: Color = Color::Cyan;
/// Дополнительный акцент для неактивных элементов и рамок.
pub const ACCENT_SOFT: Color = Color::LightBlue;
/// Цвет предупреждений и подсказок.
pub const WARN: Color = Color::Yellow;
/// Цвет ошибок и занятых состояний.
pub const ERROR: Color = Color::Red;
/// Цвет успешных состояний и свободных ресурсов.
pub const OK: Color = Color::Green;
/// Контрастный цвет неактивных подписей и рамок.
pub const MUTED: Color = Color::Gray;

/// Базовый стиль основного текста.
pub fn text_style() -> Style {
    Style::default().fg(TEXT)
}

/// Единая рамка панели с заголовком в стиле htop/btop.
pub fn panel_block(title: impl Into<String>) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", title.into().trim()))
        .border_style(Style::default().fg(MUTED))
        .title_style(
            Style::default()
                .fg(ACCENT)
                .add_modifier(Modifier::BOLD),
        )
        .padding(Padding::horizontal(1))
}

/// Рамка модального окна: двойная акцентная граница, жирный заголовок и отступы.
pub fn modal_block(title: impl Into<String>, accent: Color) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title(format!(" {} ", title.into().trim()))
        .title_alignment(Alignment::Center)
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
        .padding(Padding::horizontal(1))
}

/// Легко затемнить фон под модальным окном, чтобы оно не сливалось с таблицей.
pub fn dim_background(frame: &mut Frame, area: Rect) {
    frame
        .buffer_mut()
        .set_style(area, Style::default().add_modifier(Modifier::DIM));
}

/// Цвет шкалы/процента в зависимости от заполнения.
pub fn usage_color(percent: u16) -> Color {
    if percent >= 90 {
        ERROR
    } else if percent >= 75 {
        WARN
    } else {
        OK
    }
}

/// Цветные сегменты шкалы заполнения: заполненная часть — по уровню, пустая — серая.
pub fn usage_bar_spans(percent: u16, width: usize) -> Vec<Span<'static>> {
    let percent = percent.min(100);
    let filled = (percent as usize * width) / 100;
    let empty = width.saturating_sub(filled);
    let mut spans = Vec::with_capacity(2);
    if filled > 0 {
        spans.push(Span::styled(
            "█".repeat(filled),
            Style::default()
                .fg(usage_color(percent))
                .add_modifier(Modifier::BOLD),
        ));
    }
    if empty > 0 {
        spans.push(Span::styled(
            "░".repeat(empty),
            Style::default().fg(MUTED),
        ));
    }
    spans
}

/// Единообразно оформить строку с текстовой шкалой `usage_bar(percent, width)`.
///
/// Заполненная часть шкалы и процент подсвечиваются цветом уровня загрузки,
/// пустая часть — серым, остальной текст остаётся основным цветом.
pub fn styled_usage_line(text: impl Into<String>, bar_width: usize, percent: u16) -> Line<'static> {
    let text = text.into();
    let percent = percent.min(100);
    let bar = usage_bar(percent, bar_width);
    let color = usage_color(percent);
    let Some(index) = text.find(&bar) else {
        return Line::from(Span::styled(text, text_style()));
    };
    let before = &text[..index];
    let after = &text[index + bar.len()..];
    let mut spans = Vec::new();
    if !before.is_empty() {
        spans.push(Span::styled(before.to_string(), text_style()));
    }
    spans.extend(usage_bar_spans(percent, bar_width));
    let percent_token = format!("{percent}%");
    let percent_style = Style::default()
        .fg(color)
        .add_modifier(Modifier::BOLD);
    let mut rest = after;
    while let Some(pos) = rest.find(&percent_token) {
        if pos > 0 {
            spans.push(Span::styled(rest[..pos].to_string(), text_style()));
        }
        spans.push(Span::styled(percent_token.clone(), percent_style));
        rest = &rest[pos + percent_token.len()..];
    }
    if !rest.is_empty() {
        spans.push(Span::styled(rest.to_string(), text_style()));
    }
    Line::from(spans)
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
    /// Переключить язык интерфейса (EN/RU).
    ToggleLanguage,
    /// Запустить выбранный инстанс на вкладке «Монитор».
    MonitorStart,
    /// Остановить выбранный инстанс на вкладке «Монитор».
    MonitorStop,
    /// Перезапустить выбранный инстанс на вкладке «Монитор».
    MonitorRestart,
}

/// Видимая область строк таблицы для обработки кликов мышью.
///
/// Хранит координаты строк данных (после рамки блока и строки заголовка)
/// вместе с текущим смещением прокрутки `TableState::offset()` и общим числом
/// строк, чтобы клик по координатам терминала можно было перевести в индекс.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRowsArea {
    /// Область видимых строк данных (без рамки и заголовка).
    pub area: Rect,
    /// Индекс первой видимой строки (`TableState::offset`).
    pub offset: usize,
    /// Общее число строк в таблице.
    pub len: usize,
}

impl TableRowsArea {
    /// Построить область строк по внутренней области таблицы.
    ///
    /// `inner` — результат `Block::inner` для блока таблицы, `header_height` —
    /// высота строки заголовка таблицы, `offset` — `TableState::offset()`.
    pub fn new(inner: Rect, header_height: u16, offset: usize, len: usize) -> Self {
        let area = Rect {
            x: inner.x,
            y: inner.y.saturating_add(header_height),
            width: inner.width,
            height: inner.height.saturating_sub(header_height),
        };
        Self { area, offset, len }
    }

    /// Индекс строки данных под координатами терминала с учётом прокрутки.
    ///
    /// Возвращает `None`, если клик пришёлся на рамку, заголовок, пустое место
    /// под последней строкой или за пределами области таблицы.
    pub fn index_at(&self, column: u16, row: u16) -> Option<usize> {
        if !rect_contains(self.area, column, row) {
            return None;
        }
        let index = self.offset + usize::from(row - self.area.y);
        (index < self.len).then_some(index)
    }
}

/// Координаты кликабельных областей, собранные при последней отрисовке.
#[derive(Debug, Clone, Default)]
pub struct UiLayout {
    /// Области вкладок верхней панели.
    pub tab_buttons: Vec<(Tab, Rect)>,
    /// Области кнопок нижней панели команд.
    pub command_buttons: Vec<(CommandButton, Rect)>,
    /// Строки таблицы вкладки «Профили».
    pub profile_table: Option<TableRowsArea>,
    /// Строки таблицы вкладки «Модели».
    pub models_table: Option<TableRowsArea>,
    /// Строки таблицы вкладки «Монитор».
    pub monitor_table: Option<TableRowsArea>,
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

/// Ширина блока индикатора языка в верхней панели (рамка + `L [EN | RU]`).
const LANGUAGE_INDICATOR_WIDTH: u16 = 15;

/// Ширина строки в терминальных ячейках (латиница и кириллица — по 1).
fn text_cells(text: &str) -> u16 {
    text.chars().count().min(u16::MAX as usize) as u16
}

/// Инвертированный бейдж клавиши в стиле htop.
pub fn key_badge_span(key: &str, color: Color) -> Span<'static> {
    Span::styled(
        format!(" {key} "),
        Style::default()
            .fg(Color::Black)
            .bg(color)
            .add_modifier(Modifier::BOLD),
    )
}

/// Строка кнопки в стиле htop: инвертированный бейдж клавиши + подпись.
pub fn key_label_line(key: &str, caption: &str, badge_color: Color, caption_style: Style) -> Line<'static> {
    let mut spans = vec![key_badge_span(key, badge_color)];
    if !caption.is_empty() {
        spans.push(Span::styled(format!("{caption} "), caption_style));
    }
    Line::from(spans)
}

/// Разделить локализованную подпись кнопки вида `" s Start "` на клавишу и текст.
pub fn split_key_label(label: &str) -> (&str, &str) {
    let trimmed = label.trim();
    match trimmed.split_once(' ') {
        Some((key, caption)) => (key, caption.trim_start()),
        None => (trimmed, ""),
    }
}

/// Отрисовать верхнюю панель вкладок и вернуть области вкладок вместе с областью языка.
pub fn draw_tabs_with_language(
    frame: &mut Frame,
    area: Rect,
    active: Tab,
    lang: Language,
) -> (Vec<(Tab, Rect)>, Rect) {
    let labels: Vec<String> = Tab::ALL
        .iter()
        .map(|tab| format!(" {}:{} ", tab.number(), tab.title(lang)))
        .collect();
    let mut constraints: Vec<Constraint> = labels
        .iter()
        .map(|label| Constraint::Fill(text_cells(label).max(1)))
        .collect();
    constraints.push(Constraint::Length(LANGUAGE_INDICATOR_WIDTH));
    let chunks = Layout::horizontal(constraints).spacing(1).split(area);

    let buttons = Tab::ALL
        .iter()
        .enumerate()
        .map(|(idx, tab)| {
            let rect = chunks[idx];
            let label = labels[idx].clone();
            let style = if *tab == active {
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT).bg(Color::Blue)
            };
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(if *tab == active {
                    Style::default().fg(ACCENT)
                } else {
                    Style::default().fg(ACCENT_SOFT)
                });
            let paragraph = Paragraph::new(Line::from(label))
                .style(style)
                .alignment(Alignment::Center)
                .block(block);
            frame.render_widget(paragraph, rect);
            (*tab, rect)
        })
        .collect();

    let language_rect = chunks[4];
    draw_language_indicator(frame, language_rect, lang);
    (buttons, language_rect)
}

/// Отрисовать верхнюю панель вкладок и индикатор языка, вернуть области вкладок.
pub fn draw_tabs(frame: &mut Frame, area: Rect, active: Tab, lang: Language) -> Vec<(Tab, Rect)> {
    draw_tabs_with_language(frame, area, active, lang).0
}

/// Отрисовать индикатор `[EN | RU]` с подсветкой активного языка и бейджем `L`.
fn draw_language_indicator(frame: &mut Frame, area: Rect, lang: Language) {
    let active_style = Style::default()
        .fg(Color::Black)
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD);
    let inactive_style = Style::default().fg(MUTED);
    let en_style = if lang == Language::En {
        active_style
    } else {
        inactive_style
    };
    let ru_style = if lang == Language::Ru {
        active_style
    } else {
        inactive_style
    };
    let label = Line::from(vec![
        key_badge_span("L", ACCENT_SOFT),
        Span::styled(" [", text_style()),
        Span::styled("EN", en_style),
        Span::styled(" | ", text_style()),
        Span::styled("RU", ru_style),
        Span::styled("]", text_style()),
    ]);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT_SOFT));
    let paragraph = Paragraph::new(label)
        .alignment(Alignment::Center)
        .block(block);
    frame.render_widget(paragraph, area);
}

/// Отрисовать нижнюю панель кликабельных команд в стиле htop.
pub fn draw_command_bar(frame: &mut Frame, area: Rect, active: Tab, lang: Language) -> Vec<(CommandButton, Rect)> {
    let labels: Vec<String> = Tab::ALL
        .iter()
        .map(|tab| format!("F{}/{} {}", tab.number(), tab.number(), tab.title(lang)))
        .collect();
    let mut constraints: Vec<Constraint> = labels
        .iter()
        .map(|label| Constraint::Fill(text_cells(&format!(" {label} ")).max(1)))
        .collect();
    constraints.push(Constraint::Fill(text_cells(Dict::quit(lang)).max(1)));
    let chunks = Layout::horizontal(constraints).split(area);

    let mut buttons = Vec::with_capacity(5);

    for (idx, tab) in Tab::ALL.iter().enumerate() {
        let rect = chunks[idx];
        let label = labels[idx].clone();
        let (key, caption) = split_key_label(&label);
        let (badge_color, caption_style) = if *tab == active {
            (
                WARN,
                Style::default()
                    .fg(WARN)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (ACCENT_SOFT, Style::default().fg(TEXT))
        };
        let line = key_label_line(key, caption, badge_color, caption_style);
        let paragraph = Paragraph::new(line).alignment(Alignment::Center);
        frame.render_widget(paragraph, rect);
        buttons.push((CommandButton::Tab(*tab), rect));
    }

    let quit_rect = chunks[4];
    let quit_label = Dict::quit(lang);
    let (quit_key, quit_caption) = split_key_label(quit_label);
    let quit_line = key_label_line(
        quit_key,
        quit_caption,
        ERROR,
        Style::default()
            .fg(TEXT)
            .add_modifier(Modifier::BOLD),
    );
    let quit = Paragraph::new(quit_line).alignment(Alignment::Center);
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

/// Отформатировать необязательный процент; `None` → локализованное «н/д».
pub fn format_percent(value: Option<u32>, lang: Language) -> String {
    value
        .map(|v| format!("{}%", v.min(100)))
        .unwrap_or_else(|| Dict::n_a(lang).to_string())
}

/// Отформатировать необязательную температуру; `None` → локализованное «н/д».
pub fn format_temperature(value: Option<u32>, lang: Language) -> String {
    value
        .map(|v| format!("{v}°C"))
        .unwrap_or_else(|| Dict::n_a(lang).to_string())
}

/// Отформатировать объём в МиБ/ГиБ с учётом языка интерфейса.
pub fn format_mib(mb: u64, lang: Language) -> String {
    Dict::mib(lang, mb)
}

/// Отформатировать объём в байтах, используя МиБ/ГиБ.
pub fn format_bytes(bytes: u64, lang: Language) -> String {
    format_mib(bytes / (1024 * 1024), lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn render_command_bar(lang: Language, width: u16) -> String {
        let backend = TestBackend::new(width, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                draw_command_bar(frame, frame.area(), Tab::System, lang);
            })
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<Vec<_>>()
            .join("")
    }

    fn render_tabs(lang: Language, width: u16) -> String {
        let backend = TestBackend::new(width, 3);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                draw_tabs(frame, frame.area(), Tab::System, lang);
            })
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn command_bar_labels_and_buttons_fit_both_languages() {
        for lang in [Language::En, Language::Ru] {
            let rendered = render_command_bar(lang, 80);
            for tab in Tab::ALL {
                let expected = format!("F{}/{} {}", tab.number(), tab.number(), tab.title(lang));
                assert!(
                    rendered.contains(&expected),
                    "подпись «{expected}» обрезана для {lang:?}: {rendered:?}"
                );
            }
            let quit = Dict::quit(lang).trim();
            assert!(
                rendered.contains(quit),
                "подпись «{quit}» обрезана для {lang:?}: {rendered:?}"
            );
        }
    }

    #[test]
    fn tabs_and_language_indicator_fit_both_languages() {
        for lang in [Language::En, Language::Ru] {
            let rendered = render_tabs(lang, 80);
            for tab in Tab::ALL {
                let expected = format!("{}:{}", tab.number(), tab.title(lang));
                assert!(
                    rendered.contains(&expected),
                    "вкладка «{expected}» обрезана для {lang:?}: {rendered:?}"
                );
            }
            assert!(
                rendered.contains("[EN | RU]"),
                "индикатор языка не помещается: {rendered:?}"
            );
        }
    }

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
        assert_eq!(format_percent(None, Language::Ru), "н/д");
        assert_eq!(format_percent(None, Language::En), "n/a");
        assert_eq!(format_percent(Some(42), Language::En), "42%");
        assert_eq!(format_percent(Some(120), Language::En), "100%");
        assert_eq!(format_temperature(None, Language::Ru), "н/д");
        assert_eq!(format_temperature(None, Language::En), "n/a");
        assert_eq!(format_temperature(Some(61), Language::En), "61°C");
    }

    #[test]
    fn byte_formatting_switches_between_mib_and_gib() {
        assert_eq!(format_mib(512, Language::Ru), "512 МиБ");
        assert_eq!(format_mib(2048, Language::Ru), "2.0 ГиБ");
        assert_eq!(format_mib(512, Language::En), "512 MiB");
        assert_eq!(format_mib(2048, Language::En), "2.0 GiB");
        assert_eq!(format_bytes(1024 * 1024 * 1024, Language::En), "1.0 GiB");
    }

    #[test]
    fn layout_hit_finds_tab_quit_and_empty_area() {
        let layout = UiLayout {
            tab_buttons: vec![(Tab::Profiles, Rect::new(10, 0, 20, 3))],
            command_buttons: vec![(CommandButton::Quit, Rect::new(80, 23, 10, 1))],
            ..Default::default()
        };

        assert_eq!(layout.hit(15, 1), Some(CommandButton::Tab(Tab::Profiles)));
        assert_eq!(layout.hit(85, 23), Some(CommandButton::Quit));
        assert_eq!(layout.hit(5, 5), None);
        // Правая/нижняя границы не включены в область.
        assert_eq!(layout.hit(30, 0), None);
        assert_eq!(layout.hit(80, 24), None);
    }

    #[test]
    fn table_rows_area_excludes_border_and_header() {
        // Внутренняя область блока с рамкой и горизонтальным padding.
        let outer = Rect::new(0, 0, 40, 12);
        let inner = panel_block("table").inner(outer);
        let rows = TableRowsArea::new(inner, 1, 0, 5);
        let expected_area = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
        assert_eq!(rows.area, expected_area);

        // Первая строка данных сразу под заголовком.
        assert_eq!(rows.index_at(expected_area.x, expected_area.y), Some(0));
        assert_eq!(
            rows.index_at(
                expected_area.x + expected_area.width - 1,
                expected_area.y + 1,
            ),
            Some(1)
        );
        // Клик по рамке, заголовку и за пределами области строк игнорируется.
        assert_eq!(rows.index_at(0, 0), None);
        assert_eq!(rows.index_at(inner.x, inner.y), None);
        assert_eq!(
            rows.index_at(expected_area.x + expected_area.width, expected_area.y),
            None
        );
        assert_eq!(
            rows.index_at(
                expected_area.x,
                expected_area.y + expected_area.height,
            ),
            None
        );
        // Строки сверх общего числа данных не выбираются.
        assert_eq!(rows.index_at(expected_area.x, expected_area.y + 5), None);
    }

    #[test]
    fn table_rows_area_accounts_for_scroll_offset() {
        let inner = Rect::new(2, 3, 30, 6);
        let rows = TableRowsArea::new(inner, 1, 3, 10);
        let area = rows.area;
        assert_eq!(area, Rect::new(2, 4, 30, 5));

        // При offset = 3 верхняя видимая строка имеет индекс 3, а не 0.
        assert_eq!(rows.index_at(2, 4), Some(3));
        assert_eq!(rows.index_at(10, 5), Some(4));
        assert_eq!(rows.index_at(31, 8), Some(7));
        // Заголовок над областью строк не выбирается.
        assert_eq!(rows.index_at(2, 3), None);
        // Нижняя граница данных: offset 3 + 5 строк = 8, строка 9 не видна.
        let tall = TableRowsArea::new(Rect::new(0, 0, 10, 10), 1, 3, 5);
        assert_eq!(tall.index_at(0, 1), Some(3));
        assert_eq!(tall.index_at(0, 2), Some(4));
        assert_eq!(tall.index_at(0, 3), None);
    }
}
