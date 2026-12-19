//! Общие виджеты TUI: верхняя панель вкладок, нижняя панель команд, заглушки.
//!
//! Модуль не содержит бизнес-логики: только отрисовка и возврат `Rect`
//! кликабельных областей для обработки мышью в `app.rs`.

use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};
use ratatui::Frame;

use crate::app::{ProfileField, Tab};
use crate::i18n::{Dict, Language};
use crate::ui::theme::{
    self, ACCENT, ACCENT_BRIGHT, ACCENT_SECONDARY, BORDER, ERROR, MUTED, OK, SELECTION_BG, TEXT,
    WARN,
};

/// Совместимый ре-экспорт темы для соседних модулей и тестов.
pub use crate::ui::theme::{modal_block, panel_block, text_style};

/// Легко затемнить фон под модальным окном, чтобы оно не сливалось с таблицей.
pub fn dim_background(frame: &mut Frame, area: Rect) {
    frame
        .buffer_mut()
        .set_style(area, Style::default().add_modifier(Modifier::DIM));
}

/// Цвет шкалы/процента в зависимости от заполнения.
pub fn usage_color(percent: u16) -> Color {
    if percent > 85 {
        ERROR
    } else if percent >= 60 {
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
        .fg(TEXT)
        .bg(SELECTION_BG)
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
    /// Область правой карточки параметров профиля.
    pub profile_details: Option<Rect>,
    /// Кликабельные области полей правой карточки параметров профиля.
    pub profile_fields: Vec<(ProfileField, Rect)>,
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

    /// Попадает ли клик в правую карточку параметров профиля.
    pub fn profile_details_contains(&self, column: u16, row: u16) -> bool {
        self.profile_details
            .map(|rect| rect_contains(rect, column, row))
            .unwrap_or(false)
    }

    /// Найти поле правой карточки параметров профиля под координатами клика.
    pub fn profile_field_at(&self, column: u16, row: u16) -> Option<ProfileField> {
        self.profile_fields
            .iter()
            .find_map(|(field, rect)| rect_contains(*rect, column, row).then_some(*field))
    }
}

fn rect_contains(rect: Rect, column: u16, row: u16) -> bool {
    column >= rect.x
        && column < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

/// Ширина строки в терминальных ячейках (латиница и кириллица — по 1).
fn text_cells(text: &str) -> u16 {
    text.chars().count().min(u16::MAX as usize) as u16
}

/// Инвертированный бейдж статуса (используется для меток вкладки «Модели»).
pub fn key_badge_span(key: &str, color: Color) -> Span<'static> {
    Span::styled(
        format!(" {key} "),
        Style::default()
            .fg(Color::Black)
            .bg(color)
            .add_modifier(Modifier::BOLD),
    )
}

/// Разделить локализованную подпись кнопки вида `" s Start "` на клавишу и текст.
pub fn split_key_label(label: &str) -> (&str, &str) {
    let trimmed = label.trim();
    match trimmed.split_once(' ') {
        Some((key, caption)) => (key, caption.trim_start()),
        None => (trimmed, ""),
    }
}

/// Название и версия приложения в левой части шапки.
fn header_brand() -> String {
    format!("◈ OIM v{}", env!("CARGO_PKG_VERSION"))
}

/// Текстовая метка вкладки без маркера: `"1 Система"`.
fn tab_label(tab: Tab, lang: Language) -> String {
    format!("{} {}", tab.number(), tab.title(lang))
}

/// Отрисовать верхнюю панель вкладок и вернуть области вкладок вместе с областью языка.
///
/// Шапка — скруглённая карточка высотой 3 строки: бренд слева, вкладки по
/// центру, переключатель языка справа. Возвращаемые `Rect` точно совпадают
/// с областями отрисовки, чтобы клики мышью обрабатывались без смещений.
pub fn draw_tabs_with_language(
    frame: &mut Frame,
    area: Rect,
    active: Tab,
    lang: Language,
) -> (Vec<(Tab, Rect)>, Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let brand = header_brand();
    let brand_width = text_cells(&brand).min(inner.width);
    let language_label = "[ EN | RU ]";
    let language_width =
        text_cells(language_label).min(inner.width.saturating_sub(brand_width));
    let chunks = Layout::horizontal([
        Constraint::Length(brand_width),
        Constraint::Min(0),
        Constraint::Length(language_width),
    ])
    .split(inner);

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            brand,
            Style::default()
                .fg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ))),
        chunks[0],
    );

    let center = chunks[1];
    let entries: Vec<(Tab, String, String, u16)> = Tab::ALL
        .iter()
        .map(|tab| {
            let text = tab_label(*tab, lang);
            let marker = if *tab == active { "▸ " } else { "  " };
            let width = text_cells(marker) + text_cells(&text);
            (*tab, marker.to_string(), text, width)
        })
        .collect();
    let spacing = 2u16;
    let total = entries
        .iter()
        .map(|(_, _, _, width)| *width)
        .sum::<u16>()
        .saturating_add(spacing.saturating_mul(entries.len().saturating_sub(1) as u16));
    let mut x = center
        .x
        .saturating_add(center.width.saturating_sub(total) / 2);
    let mut buttons = Vec::with_capacity(entries.len());

    for (tab, marker, text, width) in entries {
        let rect = Rect {
            x,
            y: center.y,
            width: width.min(center.x.saturating_add(center.width).saturating_sub(x)),
            height: center.height,
        };
        let (marker_style, text_style) = if tab == active {
            (
                Style::default()
                    .fg(ACCENT_BRIGHT)
                    .add_modifier(Modifier::BOLD),
                Style::default()
                    .fg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (Style::default().fg(MUTED), Style::default().fg(MUTED))
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(marker, marker_style),
                Span::styled(text, text_style),
            ])),
            rect,
        );
        buttons.push((tab, rect));
        x = x.saturating_add(width).saturating_add(spacing);
    }

    let language_rect = chunks[2];
    draw_language_indicator(frame, language_rect, lang);
    (buttons, language_rect)
}

/// Отрисовать верхнюю панель вкладок и индикатор языка, вернуть области вкладок.
pub fn draw_tabs(frame: &mut Frame, area: Rect, active: Tab, lang: Language) -> Vec<(Tab, Rect)> {
    draw_tabs_with_language(frame, area, active, lang).0
}

/// Отрисовать переключатель `[ EN | RU ]` с подсветкой активного языка.
fn draw_language_indicator(frame: &mut Frame, area: Rect, lang: Language) {
    let active_style = Style::default()
        .fg(ACCENT_BRIGHT)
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
        Span::styled("[ ", Style::default().fg(ACCENT_SECONDARY)),
        Span::styled("EN", en_style),
        Span::styled(" | ", Style::default().fg(MUTED)),
        Span::styled("RU", ru_style),
        Span::styled(" ]", Style::default().fg(ACCENT_SECONDARY)),
    ]);
    frame.render_widget(
        Paragraph::new(label).alignment(Alignment::Right),
        area,
    );
}

/// Отрисовать нижнюю панель кликабельных команд как набор бейджей.
pub fn draw_command_bar(
    frame: &mut Frame,
    area: Rect,
    active: Tab,
    lang: Language,
) -> Vec<(CommandButton, Rect)> {
    let mut entries: Vec<(CommandButton, String)> = Tab::ALL
        .iter()
        .map(|tab| (CommandButton::Tab(*tab), tab_label(*tab, lang)))
        .collect();
    entries.push((CommandButton::Quit, Dict::quit(lang).to_string()));

    let constraints: Vec<Constraint> = entries
        .iter()
        .map(|(_, label)| Constraint::Fill(text_cells(label).saturating_add(2).max(1)))
        .collect();
    let chunks = Layout::horizontal(constraints).spacing(2).split(area);

    let mut buttons = Vec::with_capacity(entries.len());
    for (index, (command, label)) in entries.into_iter().enumerate() {
        let rect = chunks[index];
        let (key, caption) = split_key_label(&label);
        let key_color = match command {
            CommandButton::Tab(tab) if tab == active => ACCENT_BRIGHT,
            CommandButton::Tab(_) => ACCENT,
            CommandButton::Quit => ERROR,
            _ => ACCENT,
        };
        let line = theme::action_badge_line(key, caption, key_color);
        frame.render_widget(Paragraph::new(line).alignment(Alignment::Center), rect);
        buttons.push((command, rect));
    }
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
                let expected = format!("[{}] {}", tab.number(), tab.title(lang));
                assert!(
                    rendered.contains(&expected),
                    "подпись «{expected}» обрезана для {lang:?}: {rendered:?}"
                );
            }
            let quit = Dict::quit(lang);
            let (key, caption) = split_key_label(quit);
            let expected = format!("[{key}] {caption}");
            assert!(
                rendered.contains(&expected),
                "подпись «{expected}» обрезана для {lang:?}: {rendered:?}"
            );
        }
    }

    #[test]
    fn tabs_and_language_indicator_fit_both_languages() {
        for lang in [Language::En, Language::Ru] {
            let rendered = render_tabs(lang, 80);
            assert!(
                rendered.contains("◈ OIM v"),
                "название и версия не помещаются: {rendered:?}"
            );
            for tab in Tab::ALL {
                let expected = format!("{} {}", tab.number(), tab.title(lang));
                assert!(
                    rendered.contains(&expected),
                    "вкладка «{expected}» обрезана для {lang:?}: {rendered:?}"
                );
            }
            assert!(
                rendered.contains("[ EN | RU ]"),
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
