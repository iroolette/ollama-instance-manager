//! Состояние приложения, обработка событий и единый цикл `tokio::select!`.

use std::collections::BTreeMap;
use std::time::Duration;

use crossterm::event::{Event, EventStream, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use futures::StreamExt;
use tokio::sync::mpsc;

use crate::config::AppConfig;
use crate::error::{AppError, AppResult};
use crate::gpu::GpuInfo;
use crate::monitor::SystemInfo;
use crate::ollama::{ModelInfo, PullProgress};
use crate::supervisor::InstanceSnapshot;
use crate::ui::setup::TuiTerminal;
use crate::ui::{self, CommandButton, UiLayout};

/// Вкладки верхней панели.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    System,
    Profiles,
    Models,
    Monitor,
}

impl Tab {
    /// Все вкладки в порядке отображения.
    pub const ALL: [Tab; 4] = [Tab::System, Tab::Profiles, Tab::Models, Tab::Monitor];

    /// Номер вкладки (1..=4).
    pub fn number(self) -> u8 {
        match self {
            Tab::System => 1,
            Tab::Profiles => 2,
            Tab::Models => 3,
            Tab::Monitor => 4,
        }
    }

    /// Название вкладки для верхней панели.
    pub fn title(self) -> &'static str {
        match self {
            Tab::System => "Система",
            Tab::Profiles => "Профили",
            Tab::Models => "Модели",
            Tab::Monitor => "Монитор",
        }
    }

    /// Следующая вкладка (циклически).
    pub fn next(self) -> Self {
        let idx = Tab::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Tab::ALL[(idx + 1) % Tab::ALL.len()]
    }

    /// Предыдущая вкладка (циклически).
    pub fn previous(self) -> Self {
        let idx = Tab::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Tab::ALL[(idx + Tab::ALL.len() - 1) % Tab::ALL.len()]
    }
}

/// Сообщения от фоновых задач (мониторинг, загрузки, супервизор) в `App`.
#[derive(Debug, Clone)]
pub enum AppMessage {
    /// Обновлены метрики GPU.
    GpuUpdated(Vec<GpuInfo>),
    /// GPU/NVML недоступны; строка — причина для отображения в UI.
    GpuError(String),
    /// Обновлены системные метрики (RAM, Ollama, порты, диск).
    SystemUpdated(SystemInfo),
    /// Обновлены статусы/модели инстансов.
    InstancesUpdated(Vec<InstanceSnapshot>),
    /// Обновлён список установленных моделей.
    ModelsUpdated(Vec<ModelInfo>),
    /// Прогресс скачивания модели.
    PullProgress(PullProgress),
    /// Новая строка лога инстанса.
    InstanceLog { profile_name: String, line: String },
    /// Ошибка фоновой задачи для отображения пользователю.
    Error(String),
}

/// Состояние TUI-приложения.
pub struct App {
    /// Конфигурация приложения.
    pub config: AppConfig,
    /// Активная вкладка.
    pub active_tab: Tab,
    /// Флаг запроса выхода.
    pub should_quit: bool,
    /// Последние данные GPU.
    pub gpus: Vec<GpuInfo>,
    /// Причина недоступности GPU/NVML, если опрос не удался.
    pub gpu_error: Option<String>,
    /// Последние системные метрики (RAM, Ollama, порты, диск).
    pub system: SystemInfo,
    /// Последние снимки инстансов.
    pub instances: Vec<InstanceSnapshot>,
    /// Установленные модели.
    pub models: Vec<ModelInfo>,
    /// Текущий прогресс скачивания модели.
    pub pull_progress: Option<PullProgress>,
    /// Последние строки логов по имени профиля.
    pub logs: BTreeMap<String, Vec<String>>,
    /// Сообщение для пользователя (ошибки фоновых задач и т.п.).
    pub status_message: Option<String>,
    /// Кликабельные области последней отрисовки.
    pub layout: UiLayout,
    /// Отправитель сообщений для фоновых задач, запускаемых по действию.
    pub tx: mpsc::UnboundedSender<AppMessage>,
}

impl App {
    /// Создать приложение с пустым состоянием.
    pub fn new(config: AppConfig, tx: mpsc::UnboundedSender<AppMessage>) -> Self {
        Self {
            config,
            active_tab: Tab::System,
            should_quit: false,
            gpus: Vec::new(),
            gpu_error: None,
            system: SystemInfo::default(),
            instances: Vec::new(),
            models: Vec::new(),
            pull_progress: None,
            logs: BTreeMap::new(),
            status_message: None,
            layout: UiLayout::default(),
            tx,
        }
    }

    /// Обновить координаты кликабельных областей после отрисовки.
    pub fn update_layout(&mut self, layout: UiLayout) {
        self.layout = layout;
    }

    /// Переключить активную вкладку.
    pub fn select_tab(&mut self, tab: Tab) {
        self.active_tab = tab;
    }

    /// Обработать нажатие клавиши.
    pub fn on_key(&mut self, key: KeyEvent) {
        match key.code {
            crossterm::event::KeyCode::Char('q') | crossterm::event::KeyCode::Esc => {
                self.should_quit = true;
            }
            crossterm::event::KeyCode::Char('1') | crossterm::event::KeyCode::F(1) => {
                self.select_tab(Tab::System);
            }
            crossterm::event::KeyCode::Char('2') | crossterm::event::KeyCode::F(2) => {
                self.select_tab(Tab::Profiles);
            }
            crossterm::event::KeyCode::Char('3') | crossterm::event::KeyCode::F(3) => {
                self.select_tab(Tab::Models);
            }
            crossterm::event::KeyCode::Char('4') | crossterm::event::KeyCode::F(4) => {
                self.select_tab(Tab::Monitor);
            }
            crossterm::event::KeyCode::Tab => self.active_tab = self.active_tab.next(),
            crossterm::event::KeyCode::BackTab => self.active_tab = self.active_tab.previous(),
            _ => {}
        }
    }

    /// Обработать событие мыши: клик по вкладке или кнопке нижней панели.
    pub fn on_mouse(&mut self, mouse: MouseEvent) {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
            return;
        }
        if let Some(command) = self.layout.hit(mouse.column, mouse.row) {
            self.handle_command(command);
        }
    }

    /// Обработать сообщение фоновой задачи.
    pub fn handle_message(&mut self, message: AppMessage) {
        match message {
            AppMessage::GpuUpdated(gpus) => {
                self.gpus = gpus;
                self.gpu_error = None;
            }
            AppMessage::GpuError(err) => {
                self.gpus.clear();
                self.gpu_error = Some(err);
            }
            AppMessage::SystemUpdated(system) => self.system = system,
            AppMessage::InstancesUpdated(instances) => self.instances = instances,
            AppMessage::ModelsUpdated(models) => self.models = models,
            AppMessage::PullProgress(progress) => self.pull_progress = Some(progress),
            AppMessage::InstanceLog { profile_name, line } => {
                let lines = self.logs.entry(profile_name).or_default();
                lines.push(line);
                if lines.len() > 500 {
                    let excess = lines.len() - 500;
                    lines.drain(0..excess);
                }
            }
            AppMessage::Error(err) => self.status_message = Some(format!("Ошибка: {err}")),
        }
    }

    /// Тик обновления UI (зарезервировано для будущей логики).
    pub fn on_tick(&mut self) {}

    /// Обработать кликабельное действие (используется мышью и будущими хоткеями).
    pub fn handle_command(&mut self, command: CommandButton) {
        match command {
            CommandButton::Tab(tab) => self.select_tab(tab),
            CommandButton::Quit => self.should_quit = true,
        }
    }
}

/// Главный асинхронный цикл TUI.
///
/// Единый `tokio::select!` объединяет:
/// - поток событий терминала (`EventStream`: клавиатура, мышь, resize);
/// - периодический тик обновления UI;
/// - сообщения фоновых задач из `mpsc`-канала.
pub async fn run(
    terminal: &mut TuiTerminal,
    app: &mut App,
    rx: &mut mpsc::UnboundedReceiver<AppMessage>,
) -> AppResult<()> {
    let mut events = EventStream::new();
    let tick_duration = Duration::from_millis(app.config.refresh_interval_ms.max(100));
    let mut ticker = tokio::time::interval(tick_duration);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        if app.should_quit {
            break;
        }

        let mut layout = UiLayout::default();
        terminal
            .draw(|frame| {
                layout = ui::draw(frame, app);
            })
            .map_err(|err| AppError::Terminal(err.to_string()))?;
        app.update_layout(layout);

        tokio::select! {
            event = events.next() => {
                match event {
                    Some(Ok(Event::Key(key)))
                        if matches!(key.kind, crossterm::event::KeyEventKind::Press | crossterm::event::KeyEventKind::Repeat) =>
                    {
                        app.on_key(key);
                    }
                    Some(Ok(Event::Mouse(mouse))) => app.on_mouse(mouse),
                    Some(Ok(Event::Resize(_, _))) => {}
                    Some(Ok(_)) => {}
                    Some(Err(err)) => {
                        return Err(AppError::Terminal(format!("ошибка чтения событий: {err}")));
                    }
                    None => break,
                }
            }
            _ = ticker.tick() => app.on_tick(),
            message = rx.recv() => {
                if let Some(message) = message {
                    app.handle_message(message);
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};

    #[test]
    fn tab_cycles_both_directions() {
        assert_eq!(Tab::System.next(), Tab::Profiles);
        assert_eq!(Tab::Monitor.next(), Tab::System);
        assert_eq!(Tab::System.previous(), Tab::Monitor);
    }

    #[test]
    fn number_and_function_keys_switch_tabs() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(AppConfig::default(), tx);

        app.on_key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE));
        assert_eq!(app.active_tab, Tab::Models);

        app.on_key(KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE));
        assert_eq!(app.active_tab, Tab::Monitor);

        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.active_tab, Tab::System);

        app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.should_quit);
    }

    #[test]
    fn gpu_error_is_shown_and_cleared_by_next_update() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(AppConfig::default(), tx);

        app.handle_message(AppMessage::GpuError("нет NVML".to_string()));
        assert_eq!(app.gpu_error.as_deref(), Some("нет NVML"));
        assert!(app.gpus.is_empty());

        let gpu = GpuInfo {
            index: 0,
            name: "GPU".to_string(),
            total_vram_mb: 1024,
            used_vram_mb: 512,
            free_vram_mb: 512,
            temperature_c: Some(40),
            utilization_percent: Some(10),
        };
        app.handle_message(AppMessage::GpuUpdated(vec![gpu]));
        assert!(app.gpu_error.is_none());
        assert_eq!(app.gpus.len(), 1);
    }
}
