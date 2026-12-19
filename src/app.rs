//! Состояние приложения, обработка событий и единый цикл `tokio::select!`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{
    Event, EventStream, KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind,
};
use futures::StreamExt;
use tokio::sync::{mpsc, Mutex};

use crate::config::AppConfig;
use crate::error::{AppError, AppResult};
use crate::gpu::GpuInfo;
use crate::i18n::{Dict, Language};
use crate::models::{inspect_models_dir, ModelManager, ModelsDirSource, ModelsDirStatus};
use crate::monitor::{self, PortState, PortStatus, SystemInfo};
use crate::ollama::{ModelInfo, OllamaClient, PullProgress};
use crate::profiles::{InstanceProfile, KvCacheType, ProfileStore};
use crate::supervisor::{InstanceSnapshot, Supervisor};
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

    /// Заголовок вкладки.
    pub fn title(self, lang: Language) -> &'static str {
        match self {
            Tab::System => crate::i18n::Dict::tab_system(lang),
            Tab::Profiles => crate::i18n::Dict::tab_profiles(lang),
            Tab::Models => crate::i18n::Dict::tab_models(lang),
            Tab::Monitor => crate::i18n::Dict::tab_monitor(lang),
        }
    }

    /// Номер вкладки (1..=4).
    pub fn number(self) -> u8 {
        match self {
            Tab::System => 1,
            Tab::Profiles => 2,
            Tab::Models => 3,
            Tab::Monitor => 4,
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

/// Поле формы редактора профиля.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileField {
    /// Имя профиля.
    Name,
    /// `CUDA_VISIBLE_DEVICES`.
    Gpu,
    /// TCP-порт.
    Port,
    /// Хост `OLLAMA_HOST`.
    Host,
    /// Папка `OLLAMA_MODELS`.
    ModelsDir,
    /// `OLLAMA_CONTEXT_LENGTH`.
    ContextLength,
    /// `OLLAMA_NUM_PARALLEL`.
    NumParallel,
    /// `OLLAMA_MAX_LOADED_MODELS`.
    MaxLoadedModels,
    /// `OLLAMA_KEEP_ALIVE`.
    KeepAlive,
    /// `OLLAMA_FLASH_ATTENTION`.
    FlashAttention,
    /// `OLLAMA_KV_CACHE_TYPE`.
    KvCacheType,
    /// Дополнительные аргументы `ollama serve`.
    ExtraArgs,
}

impl ProfileField {
    /// Поля формы в порядке отображения.
    pub const ALL: [ProfileField; 12] = [
        Self::Name,
        Self::Gpu,
        Self::Host,
        Self::Port,
        Self::ModelsDir,
        Self::ContextLength,
        Self::KvCacheType,
        Self::NumParallel,
        Self::MaxLoadedModels,
        Self::KeepAlive,
        Self::FlashAttention,
        Self::ExtraArgs,
    ];

    /// Подпись поля в форме.
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Name => Dict::field_name(lang),
            Self::Gpu => Dict::field_gpu(lang),
            Self::Port => Dict::field_port(lang),
            Self::Host => Dict::field_host(lang),
            Self::ModelsDir => Dict::field_models_dir(lang),
            Self::ContextLength => Dict::field_context_length(lang),
            Self::NumParallel => Dict::field_num_parallel(lang),
            Self::MaxLoadedModels => Dict::field_max_loaded_models(lang),
            Self::KeepAlive => Dict::field_keep_alive(lang),
            Self::FlashAttention => Dict::field_flash_attention(lang),
            Self::KvCacheType => Dict::field_kv_cache_type(lang),
            Self::ExtraArgs => Dict::field_extra_args(lang),
        }
    }

    /// Короткий ключ поля в правой панели вкладки «Профили».
    pub fn panel_key(self, lang: Language) -> &'static str {
        match self {
            Self::Name => match lang {
                Language::En => "Name",
                Language::Ru => "Имя",
            },
            Self::Gpu => "CUDA_VISIBLE_DEVICES",
            Self::Host => "OLLAMA_HOST",
            Self::Port => Dict::table_port(lang),
            Self::ModelsDir => "OLLAMA_MODELS",
            Self::ContextLength => "OLLAMA_CONTEXT_LENGTH",
            Self::KvCacheType => "OLLAMA_KV_CACHE_TYPE",
            Self::NumParallel => "OLLAMA_NUM_PARALLEL",
            Self::MaxLoadedModels => "OLLAMA_MAX_LOADED_MODELS",
            Self::KeepAlive => "OLLAMA_KEEP_ALIVE",
            Self::FlashAttention => "OLLAMA_FLASH_ATTENTION",
            Self::ExtraArgs => match lang {
                Language::En => "Extra args",
                Language::Ru => "Доп. аргументы",
            },
        }
    }

    /// Индекс поля в векторе значений редактора.
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0)
    }
}

/// Режим модального окна редактора профиля.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileEditorMode {
    /// Создание нового профиля.
    Create,
    /// Редактирование существующего профиля.
    Edit,
}

/// Состояние модального окна редактора профиля.
///
/// Хранит значения полей как строки: разбор и валидация выполняются при
/// сохранении через [`ProfileEditor::to_profile`].
#[derive(Debug, Clone)]
pub struct ProfileEditor {
    /// Режим редактора.
    pub mode: ProfileEditorMode,
    /// Исходное имя редактируемого профиля (для переименования).
    pub original_name: Option<String>,
    /// Значения полей в порядке [`ProfileField::ALL`].
    pub values: Vec<String>,
    /// Индекс поля в фокусе.
    pub focus: usize,
    /// Ошибка валидации, отображаемая в окне.
    pub error: Option<String>,
}

impl ProfileEditor {
    /// Создать редактор для нового профиля на основе шаблона.
    pub fn for_create(template: &InstanceProfile) -> Self {
        Self {
            mode: ProfileEditorMode::Create,
            original_name: None,
            values: Self::values_from(template),
            focus: 0,
            error: None,
        }
    }

    /// Создать редактор для существующего профиля.
    pub fn for_edit(profile: &InstanceProfile) -> Self {
        Self {
            mode: ProfileEditorMode::Edit,
            original_name: Some(profile.name.clone()),
            values: Self::values_from(profile),
            focus: 0,
            error: None,
        }
    }

    fn values_from(profile: &InstanceProfile) -> Vec<String> {
        ProfileField::ALL
            .iter()
            .map(|field| match field {
                ProfileField::Name => profile.name.clone(),
                ProfileField::Gpu => optional_u32(profile.gpu_index),
                ProfileField::Port => profile.port.to_string(),
                ProfileField::Host => profile.host.clone(),
                ProfileField::ModelsDir => profile.models_dir.display().to_string(),
                ProfileField::ContextLength => optional_u32(profile.context_length),
                ProfileField::NumParallel => optional_u32(profile.num_parallel),
                ProfileField::MaxLoadedModels => optional_u32(profile.max_loaded_models),
                ProfileField::KeepAlive => profile.keep_alive.clone().unwrap_or_default(),
                ProfileField::FlashAttention => profile
                    .flash_attention
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                ProfileField::KvCacheType => profile
                    .kv_cache_type
                    .map(|value| value.as_env_value().to_string())
                    .unwrap_or_default(),
                ProfileField::ExtraArgs => profile.extra_args.join(" "),
            })
            .collect()
    }

    /// Поле в фокусе.
    pub fn focused_field(&self) -> ProfileField {
        ProfileField::ALL[self.focus.min(ProfileField::ALL.len() - 1)]
    }

    /// Значение поля.
    pub fn value(&self, field: ProfileField) -> &str {
        self.values
            .get(field.index())
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Заменить значение поля (используется формой и тестами).
    pub fn set_value(&mut self, field: ProfileField, value: impl Into<String>) {
        let index = field.index();
        if let Some(slot) = self.values.get_mut(index) {
            *slot = value.into();
        }
        self.error = None;
    }

    /// Перевести фокус на следующее поле.
    pub fn focus_next(&mut self) {
        self.focus = (self.focus + 1) % ProfileField::ALL.len();
    }

    /// Перевести фокус на предыдущее поле.
    pub fn focus_previous(&mut self) {
        self.focus = (self.focus + ProfileField::ALL.len() - 1) % ProfileField::ALL.len();
    }

    /// Вставить символ в поле в фокусе.
    pub fn insert_char(&mut self, ch: char) {
        let index = self.focused_field().index();
        if let Some(slot) = self.values.get_mut(index) {
            slot.push(ch);
        }
        self.error = None;
    }

    /// Удалить последний символ поля в фокусе.
    pub fn backspace(&mut self) {
        let index = self.focused_field().index();
        if let Some(slot) = self.values.get_mut(index) {
            slot.pop();
        }
        self.error = None;
    }

    /// Собрать и провалидировать профиль из текущих значений полей.
    pub fn to_profile(&self, lang: Language) -> AppResult<InstanceProfile> {
        let name = self.value(ProfileField::Name).trim().to_string();
        let gpu_index = parse_optional_u32(lang, "GPU", self.value(ProfileField::Gpu))?;
        let port_text = self.value(ProfileField::Port).trim();
        let port = if port_text.is_empty() {
            0
        } else {
            port_text.parse::<u16>().map_err(|_| {
                AppError::InvalidProfile(Dict::profile_port_not_number(lang, port_text))
            })?
        };
        let host = self.value(ProfileField::Host).trim().to_string();
        let models_dir_text = self.value(ProfileField::ModelsDir).trim();
        if models_dir_text.is_empty() {
            return Err(AppError::InvalidProfile(
                Dict::profiles_dir_empty(lang).to_string(),
            ));
        }
        let keep_alive_text = self.value(ProfileField::KeepAlive).trim();
        let keep_alive = if keep_alive_text.is_empty() {
            None
        } else {
            Some(keep_alive_text.to_string())
        };

        let profile = InstanceProfile {
            name,
            gpu_index,
            port,
            host,
            models_dir: PathBuf::from(models_dir_text),
            keep_alive,
            num_parallel: parse_optional_u32(
                lang,
                Dict::field_num_parallel(lang),
                self.value(ProfileField::NumParallel),
            )?,
            max_loaded_models: parse_optional_u32(
                lang,
                Dict::field_max_loaded_models(lang),
                self.value(ProfileField::MaxLoadedModels),
            )?,
            context_length: parse_optional_u32(
                lang,
                Dict::field_context_length(lang),
                self.value(ProfileField::ContextLength),
            )?,
            flash_attention: parse_optional_bool(
                lang,
                Dict::field_flash_attention(lang),
                self.value(ProfileField::FlashAttention),
            )?,
            kv_cache_type: parse_kv_cache_type(lang, self.value(ProfileField::KvCacheType))?,
            extra_args: self
                .value(ProfileField::ExtraArgs)
                .split_whitespace()
                .map(str::to_string)
                .collect(),
        };
        if profile.name.trim().is_empty() {
            return Err(AppError::InvalidProfile(
                Dict::profile_name_empty(lang).to_string(),
            ));
        }
        if profile.port == 0 {
            return Err(AppError::InvalidProfile(
                Dict::profile_port_range(lang).to_string(),
            ));
        }
        if profile.host.trim().is_empty() {
            return Err(AppError::InvalidProfile(
                Dict::profile_host_empty(lang).to_string(),
            ));
        }
        profile.validate()?;
        Ok(profile)
    }
}

/// Подтверждение удаления профиля.
#[derive(Debug, Clone)]
pub struct ProfileDeleteConfirm {
    /// Имя удаляемого профиля.
    pub name: String,
    /// Фокус на кнопке «Да» (иначе — на «Нет»).
    pub focus_yes: bool,
}

/// Открытое модальное окно вкладки «Профили».
#[derive(Debug, Clone)]
pub enum ProfileModal {
    /// Редактор создания/изменения профиля.
    Editor(ProfileEditor),
    /// Подтверждение удаления профиля.
    Delete(ProfileDeleteConfirm),
}

/// Состояние модального окна ввода имени модели для скачивания.
#[derive(Debug, Clone, Default)]
pub struct ModelPullInput {
    /// Введённое имя модели.
    pub input: String,
    /// Ошибка ввода или скачивания, отображаемая в окне.
    pub error: Option<String>,
}

/// Подтверждение удаления модели.
#[derive(Debug, Clone)]
pub struct ModelDeleteConfirm {
    /// Имя удаляемой модели.
    pub name: String,
    /// Фокус на кнопке «Да» (иначе — на «Нет»).
    pub focus_yes: bool,
}

/// Состояние модального окна ввода пути к папке моделей.
#[derive(Debug, Clone, Default)]
pub struct ModelsDirInput {
    /// Введённый путь.
    pub input: String,
    /// Ошибка ввода.
    pub error: Option<String>,
    /// Актуальный статус папки для индикатора в модальном окне.
    pub status: ModelsDirStatus,
}

impl ModelsDirInput {
    /// Пересчитать статус папки по текущему тексту поля.
    fn refresh_status(&mut self) {
        let trimmed = self.input.trim();
        self.status = if trimmed.is_empty() {
            ModelsDirStatus::Unchecked
        } else {
            inspect_models_dir(std::path::Path::new(trimmed))
        };
    }
}

/// Открытое модальное окно вкладки «Модели».
#[derive(Debug, Clone)]
pub enum ModelsModal {
    /// Ввод имени модели и прогресс скачивания.
    Pull(ModelPullInput),
    /// Подтверждение удаления модели.
    Delete(ModelDeleteConfirm),
    /// Ввод пути к папке моделей.
    ModelsDir(ModelsDirInput),
}

fn optional_u32(value: Option<u32>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

/// Текст ошибки без языкового префикса `AppError`.
fn error_detail(err: &AppError) -> String {
    match err {
        AppError::Io(err) => err.to_string(),
        AppError::TomlDeserialize(err) => err.to_string(),
        AppError::TomlSerialize(err) => err.to_string(),
        AppError::Http(err) => err.to_string(),
        AppError::Terminal(message)
        | AppError::Gpu(message)
        | AppError::InvalidProfile(message) => message.clone(),
        AppError::NotImplemented(name) => (*name).to_string(),
    }
}

fn parse_optional_u32(lang: Language, label: &str, raw: &str) -> AppResult<Option<u32>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    raw.parse::<u32>()
        .map(Some)
        .map_err(|_| AppError::InvalidProfile(Dict::expected_uint(lang, label, raw)))
}

fn parse_optional_bool(lang: Language, label: &str, raw: &str) -> AppResult<Option<bool>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match raw.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "да" => Ok(Some(true)),
        "false" | "0" | "no" | "off" | "нет" => Ok(Some(false)),
        _ => Err(AppError::InvalidProfile(Dict::expected_bool(lang, label, raw))),
    }
}

fn parse_kv_cache_type(lang: Language, raw: &str) -> AppResult<Option<KvCacheType>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match raw.to_ascii_lowercase().as_str() {
        "f16" => Ok(Some(KvCacheType::F16)),
        "q8_0" => Ok(Some(KvCacheType::Q8_0)),
        "q4_0" => Ok(Some(KvCacheType::Q4_0)),
        _ => Err(AppError::InvalidProfile(Dict::invalid_kv_cache(lang, raw))),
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
    /// Скачивание модели завершено; `error` — текст ошибки при неудаче.
    PullFinished {
        /// Имя модели.
        model: String,
        /// Ошибка скачивания, если есть.
        error: Option<String>,
    },
    /// Удаление модели завершено; `error` — текст ошибки при неудаче.
    ModelDeleted {
        /// Имя модели.
        model: String,
        /// Ошибка удаления, если есть.
        error: Option<String>,
    },
    /// Новая строка лога инстанса.
    InstanceLog { profile_name: String, line: String },
    /// Ошибка фоновой задачи для отображения пользователю.
    Error(String),
}

/// Действие над выбранным инстансом на вкладке «Монитор».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorAction {
    /// Запустить инстанс.
    Start,
    /// Остановить инстанс.
    Stop,
    /// Перезапустить инстанс.
    Restart,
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
    /// Супервизор инстансов, общий с фоновыми задачами действий.
    pub supervisor: Arc<Mutex<Supervisor>>,
    /// Хранилище профилей инстансов.
    pub profiles: ProfileStore,
    /// Индекс выбранного профиля в списке.
    pub profile_selected: usize,
    /// Фокус на правой панели параметров профиля (иначе — на списке профилей).
    pub profile_panel_focused: bool,
    /// Индекс выбранного поля в правой панели параметров.
    pub profile_field_index: usize,
    /// Активно ли inline-редактирование поля правой панели.
    pub profile_editing: bool,
    /// Временные значения полей выбранного профиля для inline-редактирования.
    pub profile_inline: Option<ProfileEditor>,
    /// Индекс выбранного профиля на вкладке «Монитор».
    pub monitor_selected: usize,
    /// Прокрутка логов выбранного инстанса (строк от конца).
    pub monitor_log_scroll: usize,
    /// Открытое модальное окно вкладки «Профили».
    pub profile_modal: Option<ProfileModal>,
    /// Установленные модели.
    pub models: Vec<ModelInfo>,
    /// Индекс выбранной модели в списке.
    pub model_selected: usize,
    /// Открытое модальное окно вкладки «Модели».
    pub model_modal: Option<ModelsModal>,
    /// Текущий прогресс скачивания модели.
    pub pull_progress: Option<PullProgress>,
    /// Идёт ли сейчас скачивание модели.
    pub pull_in_progress: bool,
    /// Менеджер моделей и общей папки `OLLAMA_MODELS`.
    pub model_manager: ModelManager,
    /// Последние строки логов по имени профиля.
    pub logs: BTreeMap<String, Vec<String>>,
    /// Сообщение для пользователя (ошибки фоновых задач и т.п.).
    pub status_message: Option<String>,
    /// Смещение прокрутки таблицы профилей (`TableState::offset()`).
    pub profile_table_offset: usize,
    /// Смещение прокрутки таблицы моделей (`TableState::offset()`).
    pub model_table_offset: usize,
    /// Смещение прокрутки таблицы инстансов на вкладке «Монитор».
    pub monitor_table_offset: usize,
    /// Кликабельные области последней отрисовки.
    pub layout: UiLayout,
    /// Отправитель сообщений для фоновых задач, запускаемых по действию.
    pub tx: mpsc::UnboundedSender<AppMessage>,
    /// Переопределение пути сохранения `config.toml` (используется в тестах).
    config_path_override: Option<PathBuf>,
}

impl App {
    /// Создать приложение с пустым состоянием.
    pub fn new(config: AppConfig, tx: mpsc::UnboundedSender<AppMessage>) -> Self {
        let lang = config.language;
        let mut status_message = None;
        let mut profiles = match ProfileStore::load(&config.profiles_file) {
            Ok(store) => store,
            Err(err) => {
                status_message = Some(Dict::profiles_load_error(lang, &error_detail(&err)));
                ProfileStore::default()
            }
        };
        if let Err(err) = profiles.ensure_default(config.models_dir.clone()) {
            status_message = Some(Dict::default_profile_error(lang, &error_detail(&err)));
        }

        let mut supervisor = Supervisor::new(&config);
        supervisor.set_event_tx(tx.clone());
        let supervisor = Arc::new(Mutex::new(supervisor));
        let model_manager = ModelManager::new(config.models_dir.clone());

        let mut app = Self {
            config,
            active_tab: Tab::System,
            should_quit: false,
            gpus: Vec::new(),
            gpu_error: None,
            system: SystemInfo::default(),
            instances: Vec::new(),
            supervisor,
            profiles,
            profile_selected: 0,
            profile_panel_focused: false,
            profile_field_index: 0,
            profile_editing: false,
            profile_inline: None,
            monitor_selected: 0,
            monitor_log_scroll: 0,
            profile_modal: None,
            models: Vec::new(),
            model_selected: 0,
            model_modal: None,
            pull_progress: None,
            pull_in_progress: false,
            model_manager,
            logs: BTreeMap::new(),
            status_message,
            profile_table_offset: 0,
            model_table_offset: 0,
            monitor_table_offset: 0,
            layout: UiLayout::default(),
            tx,
            config_path_override: None,
        };
        app.refresh_ports();
        app
    }

    /// Имена профилей в порядке отображения списка.
    pub fn profile_names(&self) -> Vec<String> {
        self.profiles.profiles.keys().cloned().collect()
    }

    /// Выбранный профиль, если список не пуст.
    pub fn selected_profile(&self) -> Option<&InstanceProfile> {
        self.profiles.profiles.values().nth(self.profile_selected)
    }

    /// Выбранный на вкладке «Монитор» профиль.
    pub fn selected_monitor_profile(&self) -> Option<&InstanceProfile> {
        self.profiles.profiles.values().nth(self.monitor_selected)
    }

    /// Снимок инстанса по имени профиля (если уже известен супервизору).
    pub fn instance_snapshot(&self, profile_name: &str) -> Option<&InstanceSnapshot> {
        self.instances
            .iter()
            .find(|snapshot| snapshot.profile_name == profile_name)
    }

    /// Выбранная модель в списке установленных.
    pub fn selected_model(&self) -> Option<&ModelInfo> {
        self.models.get(self.model_selected)
    }

    /// Активный (запущенный) профиль, чьи параметры используются для моделей.
    pub fn active_models_profile(&self) -> Option<&InstanceProfile> {
        self.instances
            .iter()
            .find(|snapshot| snapshot.status.is_active())
            .and_then(|snapshot| self.profiles.get(&snapshot.profile_name))
            .filter(|profile| !profile.models_dir.as_os_str().is_empty())
    }

    /// Эффективный путь к папке моделей и источник, откуда он взят.
    pub fn models_dir_view(&self) -> (PathBuf, ModelsDirSource) {
        match self.active_models_profile() {
            Some(profile) => (
                profile.models_dir.clone(),
                ModelsDirSource::ActiveProfile(profile.name.clone()),
            ),
            None => (self.config.models_dir.clone(), ModelsDirSource::Config),
        }
    }

    /// Обновить координаты кликабельных областей после отрисовки.
    ///
    /// Запоминает смещения прокрутки таблиц, чтобы сохранять позицию
    /// `TableState::offset()` между кадрами и не допускать скачков после клика.
    pub fn update_layout(&mut self, layout: UiLayout) {
        if let Some(rows) = layout.profile_table {
            self.profile_table_offset = rows.offset;
        }
        if let Some(rows) = layout.models_table {
            self.model_table_offset = rows.offset;
        }
        if let Some(rows) = layout.monitor_table {
            self.monitor_table_offset = rows.offset;
        }
        self.layout = layout;
    }

    /// Переключить активную вкладку.
    pub fn select_tab(&mut self, tab: Tab) {
        let changed = self.active_tab != tab;
        self.active_tab = tab;
        if changed && tab == Tab::Models {
            self.request_models_refresh();
        }
    }

    /// Открыто ли модальное окно с текстовым вводом или идёт inline-ввод.
    fn is_text_input_modal_open(&self) -> bool {
        self.profile_editing
            || matches!(self.profile_modal, Some(ProfileModal::Editor(_)))
            || matches!(
                self.model_modal,
                Some(ModelsModal::Pull(_) | ModelsModal::ModelsDir(_))
            )
    }

    /// Сохранить конфигурацию (с учётом тестового переопределения пути).
    fn save_config(&self) -> AppResult<()> {
        match &self.config_path_override {
            Some(path) => self.config.save_to(path),
            None => self.config.save(),
        }
    }

    /// Является ли клавиша переключателем языка в текущем состоянии UI.
    ///
    /// В текстовых модальных окнах и в подтверждениях удаления (где `д` —
    /// это «да») кириллический алиас не перехватывается.
    fn is_language_toggle_key(&self, code: KeyCode) -> bool {
        if self.is_text_input_modal_open() {
            return false;
        }
        match code {
            KeyCode::Char('l' | 'L') => true,
            KeyCode::Char('д' | 'Д') => {
                !matches!(self.profile_modal, Some(ProfileModal::Delete(_)))
                    && !matches!(self.model_modal, Some(ModelsModal::Delete(_)))
            }
            _ => false,
        }
    }

    /// Переключить язык интерфейса и сразу сохранить конфигурацию.
    pub fn toggle_language(&mut self) {
        self.config.language = self.config.language.toggle();
        if let Err(err) = self.save_config() {
            let lang = self.config.language;
            self.status_message = Some(Dict::config_save_error(lang, &error_detail(&err)));
        }
    }

    /// Порты активных управляемых инстансов.
    fn active_instance_ports(&self) -> Vec<u16> {
        self.instances
            .iter()
            .filter(|snapshot| snapshot.status.is_active())
            .filter_map(|snapshot| {
                self.profiles
                    .get(&snapshot.profile_name)
                    .map(|profile| profile.port)
            })
            .collect()
    }

    /// Перепроверить порты текущих профилей и обновить список на вкладке «Система».
    fn refresh_ports(&mut self) {
        let mut ports = monitor::collect_ports(&self.config, &self.profiles);
        let active_ports = self.active_instance_ports();
        mark_instance_ports(&mut ports, &active_ports);
        self.system.ports = ports;
    }

    /// Обработать нажатие клавиши.
    ///
    /// Пока открыто модальное окно или активно inline-редактирование поля
    /// профиля, все клавиши (включая `q`, `L/L` и `1`-`4`) направляются в
    /// текстовый ввод: глобальные хоткеи и выход не срабатывают.
    pub fn on_key(&mut self, key: KeyEvent) {
        if self.profile_editing {
            self.on_profile_inline_edit_key(key);
            return;
        }
        if self.is_language_toggle_key(key.code) {
            self.toggle_language();
            return;
        }

        if self.profile_modal.is_some() {
            self.on_modal_key(key);
            return;
        }
        if self.model_modal.is_some() {
            self.on_models_modal_key(key);
            return;
        }

        if self.active_tab == Tab::Profiles
            && self.profile_panel_focused
            && self.on_profile_panel_key(key)
        {
            return;
        }

        match key.code {
            KeyCode::Char('q')
                if self.profile_modal.is_none() && self.model_modal.is_none() =>
            {
                self.should_quit = true
            }
            KeyCode::Esc
                if self.profile_modal.is_none() && self.model_modal.is_none() =>
            {
                self.should_quit = true
            }
            KeyCode::Char('1') | KeyCode::F(1) => self.select_tab(Tab::System),
            KeyCode::Char('2') | KeyCode::F(2) => self.select_tab(Tab::Profiles),
            KeyCode::Char('3') | KeyCode::F(3) => self.select_tab(Tab::Models),
            KeyCode::Char('4') | KeyCode::F(4) => self.select_tab(Tab::Monitor),
            KeyCode::Tab => self.active_tab = self.active_tab.next(),
            KeyCode::BackTab => self.active_tab = self.active_tab.previous(),
            KeyCode::Right if self.active_tab == Tab::Profiles => {
                self.focus_profile_panel(None);
            }
            KeyCode::Up if self.active_tab == Tab::Profiles => self.select_previous_profile(),
            KeyCode::Down if self.active_tab == Tab::Profiles => self.select_next_profile(),
            KeyCode::Char('n') if self.active_tab == Tab::Profiles => {
                self.create_profile_inline();
            }
            KeyCode::Char('e') if self.active_tab == Tab::Profiles => {
                if self.profile_panel_focused {
                    self.start_profile_field_edit();
                } else {
                    self.focus_profile_panel(None);
                }
            }
            KeyCode::Enter if self.active_tab == Tab::Profiles => {
                self.focus_profile_panel(None);
            }
            KeyCode::Char('d') | KeyCode::Delete if self.active_tab == Tab::Profiles => {
                self.open_delete_confirm();
            }
            KeyCode::Up if self.active_tab == Tab::Models => self.select_previous_model(),
            KeyCode::Down if self.active_tab == Tab::Models => self.select_next_model(),
            KeyCode::Char('p') | KeyCode::Char('з') if self.active_tab == Tab::Models => {
                self.open_pull_modal();
            }
            KeyCode::Char('d') | KeyCode::Delete if self.active_tab == Tab::Models => {
                self.open_model_delete_confirm();
            }
            KeyCode::Char('r') | KeyCode::Char('к') if self.active_tab == Tab::Models => {
                self.request_models_refresh();
            }
            KeyCode::Char('m') | KeyCode::Char('ь') if self.active_tab == Tab::Models => {
                self.open_models_dir_modal();
            }
            KeyCode::Up if self.active_tab == Tab::Monitor => self.select_previous_monitor(),
            KeyCode::Down if self.active_tab == Tab::Monitor => self.select_next_monitor(),
            KeyCode::PageUp if self.active_tab == Tab::Monitor => self.scroll_monitor_logs(10),
            KeyCode::PageDown if self.active_tab == Tab::Monitor => {
                self.scroll_monitor_logs_down(10);
            }
            KeyCode::Home if self.active_tab == Tab::Monitor => self.monitor_log_scroll = 0,
            KeyCode::Char('s') | KeyCode::Char('ы') if self.active_tab == Tab::Monitor => {
                self.trigger_selected_monitor_action(MonitorAction::Start);
            }
            KeyCode::Char('o') | KeyCode::Char('щ') if self.active_tab == Tab::Monitor => {
                self.trigger_selected_monitor_action(MonitorAction::Stop);
            }
            KeyCode::Char('r') | KeyCode::Char('к') if self.active_tab == Tab::Monitor => {
                self.trigger_selected_monitor_action(MonitorAction::Restart);
            }
            _ => {}
        }
    }

    /// Обработать клавишу в открытом модальном окне.
    fn on_modal_key(&mut self, key: KeyEvent) {
        let Some(mut modal) = self.profile_modal.take() else {
            return;
        };

        match &mut modal {
            ProfileModal::Editor(editor) => match key.code {
                KeyCode::Esc => return,
                KeyCode::Enter => match self.apply_editor(editor) {
                    Ok(()) => return,
                    Err(err) => editor.error = Some(error_detail(&err)),
                },
                KeyCode::Tab | KeyCode::Down => editor.focus_next(),
                KeyCode::BackTab | KeyCode::Up => editor.focus_previous(),
                KeyCode::Backspace => editor.backspace(),
                KeyCode::Char(ch) => editor.insert_char(ch),
                _ => {}
            },
            ProfileModal::Delete(confirm) => match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Char('н') => {
                    return;
                }
                KeyCode::Left
                | KeyCode::Right
                | KeyCode::Tab
                | KeyCode::BackTab
                | KeyCode::Char(' ') => confirm.focus_yes = !confirm.focus_yes,
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Char('д') => {
                    self.delete_profile(&confirm.name);
                    return;
                }
                KeyCode::Enter => {
                    if confirm.focus_yes {
                        self.delete_profile(&confirm.name);
                    }
                    return;
                }
                _ => {}
            },
        }

        self.profile_modal = Some(modal);
    }

    /// Обработать клавишу при фокусе на правой панели параметров профиля.
    ///
    /// Возвращает `true`, если клавиша обработана навигацией/редактированием
    /// полей и не должна попадать в глобальные хоткеи.
    fn on_profile_panel_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Up => {
                self.move_profile_field(-1);
                true
            }
            KeyCode::Down => {
                self.move_profile_field(1);
                true
            }
            KeyCode::Left => {
                self.focus_profile_list();
                true
            }
            KeyCode::Right => true,
            KeyCode::Enter => {
                self.start_profile_field_edit();
                true
            }
            KeyCode::Char(' ')
                if self.selected_profile_field() == Some(ProfileField::FlashAttention) =>
            {
                self.toggle_flash_attention_inline();
                true
            }
            _ => false,
        }
    }

    /// Обработать клавишу во время inline-редактирования поля профиля.
    fn on_profile_inline_edit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter | KeyCode::Esc => self.finish_profile_field_edit(),
            KeyCode::Backspace => {
                if let Some(editor) = &mut self.profile_inline {
                    editor.backspace();
                }
            }
            KeyCode::Char(ch) => {
                if let Some(editor) = &mut self.profile_inline {
                    editor.insert_char(ch);
                }
            }
            _ => {}
        }
    }

    /// Перевести фокус на правую панель параметров выбранного профиля.
    fn focus_profile_panel(&mut self, field: Option<ProfileField>) {
        let Some(profile) = self.selected_profile().cloned() else {
            return;
        };
        self.profile_panel_focused = true;
        self.profile_editing = false;
        if let Some(field) = field {
            self.profile_field_index = ProfileField::ALL
                .iter()
                .position(|item| *item == field)
                .unwrap_or(0);
        }
        self.profile_field_index = self
            .profile_field_index
            .min(ProfileField::ALL.len().saturating_sub(1));
        let mut editor = ProfileEditor::for_edit(&profile);
        editor.focus = self.profile_field_index;
        self.profile_inline = Some(editor);
    }

    /// Перевести фокус обратно на список профилей.
    fn focus_profile_list(&mut self) {
        self.profile_panel_focused = false;
        self.profile_editing = false;
        self.profile_inline = None;
    }

    /// Выбранное поле правой панели.
    fn selected_profile_field(&self) -> Option<ProfileField> {
        ProfileField::ALL.get(self.profile_field_index).copied()
    }

    /// Переместить выбор поля правой панели по кругу.
    fn move_profile_field(&mut self, delta: isize) {
        let len = ProfileField::ALL.len() as isize;
        let current = self.profile_field_index as isize;
        self.profile_field_index = (current + delta).rem_euclid(len) as usize;
        if let Some(editor) = &mut self.profile_inline {
            editor.focus = self.profile_field_index;
        }
    }

    /// Начать inline-редактирование выбранного поля.
    fn start_profile_field_edit(&mut self) {
        if self.profile_inline.is_none() {
            self.focus_profile_panel(None);
        }
        if let Some(editor) = &mut self.profile_inline {
            editor.focus = self.profile_field_index;
            editor.error = None;
            self.profile_editing = true;
        }
    }

    /// Переключить булево `OLLAMA_FLASH_ATTENTION` и начать его правку.
    fn toggle_flash_attention_inline(&mut self) {
        if self.profile_inline.is_none() {
            self.focus_profile_panel(Some(ProfileField::FlashAttention));
        }
        if let Some(editor) = &mut self.profile_inline {
            editor.focus = self.profile_field_index;
            let current = editor
                .value(ProfileField::FlashAttention)
                .trim()
                .to_ascii_lowercase();
            let next = match current.as_str() {
                "true" | "1" | "yes" | "on" => "false",
                _ => "true",
            };
            editor.set_value(ProfileField::FlashAttention, next);
            self.profile_editing = true;
        }
    }

    /// Завершить inline-редактирование и сразу сохранить профиль в `profiles.toml`.
    fn finish_profile_field_edit(&mut self) {
        if !self.profile_editing {
            return;
        }
        let Some(editor) = self.profile_inline.clone() else {
            self.profile_editing = false;
            return;
        };
        match self.apply_editor(&editor) {
            Ok(()) => {
                self.profile_editing = false;
                if let Some(profile) = self.selected_profile().cloned() {
                    let mut next = ProfileEditor::for_edit(&profile);
                    next.focus = self.profile_field_index;
                    self.profile_inline = Some(next);
                } else {
                    self.profile_inline = None;
                }
            }
            Err(err) => {
                let message = error_detail(&err);
                if let Some(inline) = &mut self.profile_inline {
                    inline.error = Some(message);
                }
            }
        }
    }

    /// Открыть модальное окно ввода пути к папке моделей.
    fn open_models_dir_modal(&mut self) {
        let current = self.config.models_dir.display().to_string();
        let mut input = ModelsDirInput {
            input: current,
            error: None,
            status: ModelsDirStatus::Unchecked,
        };
        input.refresh_status();
        self.model_modal = Some(ModelsModal::ModelsDir(input));
    }

    /// Обработать клавишу в модальном окне ввода пути к папке моделей.
    fn on_models_dir_input_key(&mut self, key: KeyEvent) {
        if self.model_modal.is_none() {
            return;
        }
        match key.code {
            KeyCode::Esc => {
                self.model_modal = None;
            }
            KeyCode::Enter => {
                let lang = self.config.language;
                let Some(ModelsModal::ModelsDir(input)) = &self.model_modal else {
                    return;
                };
                let new_path = input.input.trim().to_string();
                if new_path.is_empty() {
                    if let Some(ModelsModal::ModelsDir(input)) = &mut self.model_modal {
                        input.error = Some(Dict::models_dir_required(lang).to_string());
                    }
                } else {
                    self.apply_models_dir_change(new_path);
                }
            }
            KeyCode::Backspace => {
                if let Some(ModelsModal::ModelsDir(input)) = &mut self.model_modal {
                    input.input.pop();
                    input.error = None;
                    input.refresh_status();
                }
            }
            KeyCode::Char(ch) => {
                if let Some(ModelsModal::ModelsDir(input)) = &mut self.model_modal {
                    input.input.push(ch);
                    input.error = None;
                    input.refresh_status();
                }
            }
            _ => {}
        }
    }

    /// Применить изменение пути к папке моделей.
    fn apply_models_dir_change(&mut self, new_path: String) {
        let lang = self.config.language;
        let new_dir = PathBuf::from(&new_path);
        let old_dir = self.config.models_dir.clone();

        // Создаём директорию, если её нет
        if let Err(err) = std::fs::create_dir_all(&new_dir) {
            if let Some(ModelsModal::ModelsDir(input)) = &mut self.model_modal {
                input.error = Some(Dict::create_dir_error(lang, &err.to_string()));
            }
            return;
        }

        // Обновляем конфигурацию и применяем изменения в памяти даже при
        // ошибке сохранения, чтобы пользователь увидел причину в статусе.
        self.config.models_dir = new_dir.clone();
        let config_save_result = self.save_config();

        // Обновляем менеджер моделей
        self.model_manager = ModelManager::new(new_dir.clone());

        // Синхронизируем только профили, у которых OLLAMA_MODELS совпадал со
        // старым путём или был пустым: профили с собственным путём не трогаем.
        let mut profiles_changed = false;
        for profile in self.profiles.profiles.values_mut() {
            if profile.models_dir == old_dir || profile.models_dir.as_os_str().is_empty() {
                profile.models_dir = new_dir.clone();
                profiles_changed = true;
            }
        }
        if profiles_changed {
            self.save_profiles();
        }

        // Закрываем модальное окно и обновляем список моделей
        self.model_modal = None;
        self.status_message = Some(match config_save_result {
            Ok(()) => Dict::models_dir_changed(lang, &new_path),
            Err(err) => Dict::config_save_error(lang, &error_detail(&err)),
        });
        self.request_models_refresh();
    }

    /// Обработать клавишу в модальном окне вкладки «Модели».
    ///
    /// Пока окно открыто (в том числе в режиме ввода имени модели), все
    /// клавиши, включая `q` и `1`-`4`, направляются в него.
    fn on_models_modal_key(&mut self, key: KeyEvent) {
        let lang = self.config.language;
        let Some(mut modal) = self.model_modal.take() else {
            return;
        };

        match &mut modal {
            ModelsModal::Pull(input) => {
                if self.pull_in_progress {
                    // Во время скачивания ввод заморожен; Esc лишь скрывает
                    // окно, не прерывая фоновую загрузку.
                    if key.code != KeyCode::Esc {
                        self.model_modal = Some(modal);
                    }
                    return;
                }
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => {
                        let model = input.input.trim().to_string();
                        if model.is_empty() {
                            input.error =
                                Some(Dict::model_name_required(lang).to_string());
                        } else {
                            self.model_modal = Some(modal);
                            self.start_model_pull(model);
                            return;
                        }
                    }
                    KeyCode::Backspace => {
                        input.input.pop();
                        input.error = None;
                    }
                    KeyCode::Char(ch) => {
                        input.input.push(ch);
                        input.error = None;
                    }
                    _ => {}
                }
            }
            ModelsModal::Delete(confirm) => match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Char('н') => {
                    return;
                }
                KeyCode::Left
                | KeyCode::Right
                | KeyCode::Tab
                | KeyCode::BackTab
                | KeyCode::Char(' ') => confirm.focus_yes = !confirm.focus_yes,
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Char('д') => {
                    let name = confirm.name.clone();
                    self.start_model_delete(name);
                    return;
                }
                KeyCode::Enter => {
                    if confirm.focus_yes {
                        let name = confirm.name.clone();
                        self.start_model_delete(name);
                    }
                    return;
                }
                _ => {}
            },
            ModelsModal::ModelsDir(_) => {
                let mut apply_path: Option<String> = None;
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => {
                        if let ModelsModal::ModelsDir(input) = &mut modal {
                            let path = input.input.trim().to_string();
                            if path.is_empty() {
                                input.error = Some(Dict::models_dir_required(lang).to_string());
                            } else {
                                apply_path = Some(path);
                            }
                        }
                    }
                    KeyCode::Backspace => {
                        if let ModelsModal::ModelsDir(input) = &mut modal {
                            input.input.pop();
                            input.error = None;
                            input.refresh_status();
                        }
                    }
                    KeyCode::Char(ch) => {
                        if let ModelsModal::ModelsDir(input) = &mut modal {
                            input.input.push(ch);
                            input.error = None;
                            input.refresh_status();
                        }
                    }
                    _ => {}
                }
                if let Some(path) = apply_path {
                    // Возвращаем модальное окно, чтобы apply смог записать
                    // ошибку создания каталога, и применяем изменение.
                    self.model_modal = Some(modal);
                    self.apply_models_dir_change(path);
                    return;
                }
                // Оставляем окно открытым.
                self.model_modal = Some(modal);
                return;
            }
        }

        self.model_modal = Some(modal);
    }

    /// Обработать событие мыши: клик по вкладке, кнопке или строке таблицы.
    pub fn on_mouse(&mut self, mouse: MouseEvent) {
        if self.profile_modal.is_some() || self.model_modal.is_some() {
            return;
        }
        if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
            return;
        }
        if self.profile_editing {
            self.finish_profile_field_edit();
            if self.profile_editing {
                return;
            }
        }
        if let Some(command) = self.layout.hit(mouse.column, mouse.row) {
            self.handle_command(command);
            return;
        }
        if self.active_tab == Tab::Profiles {
            if let Some(field) = self.layout.profile_field_at(mouse.column, mouse.row) {
                self.focus_profile_panel(Some(field));
                return;
            }
            if self
                .layout
                .profile_details_contains(mouse.column, mouse.row)
            {
                self.focus_profile_panel(None);
                return;
            }
        }
        let rows = match self.active_tab {
            Tab::Profiles => self.layout.profile_table,
            Tab::Models => self.layout.models_table,
            Tab::Monitor => self.layout.monitor_table,
            Tab::System => None,
        };
        let Some(index) = rows.and_then(|rows| rows.index_at(mouse.column, mouse.row)) else {
            return;
        };
        match self.active_tab {
            Tab::Profiles => {
                self.profile_selected = index;
                self.focus_profile_list();
            }
            Tab::Models => self.model_selected = index,
            Tab::Monitor => {
                self.monitor_selected = index;
                self.monitor_log_scroll = 0;
            }
            Tab::System => {}
        }
    }

    /// Обработать сообщение фоновой задачи.
    pub fn handle_message(&mut self, message: AppMessage) {
        let lang = self.config.language;
        match message {
            AppMessage::GpuUpdated(gpus) => {
                self.gpus = gpus;
                self.gpu_error = None;
            }
            AppMessage::GpuError(err) => {
                self.gpus.clear();
                self.gpu_error = Some(err);
            }
            AppMessage::SystemUpdated(mut system) => {
                let active_ports = self.active_instance_ports();
                mark_instance_ports(&mut system.ports, &active_ports);
                self.system = system;
            }
            AppMessage::InstancesUpdated(instances) => {
                self.instances = instances;
                self.refresh_ports();
            }
            AppMessage::ModelsUpdated(models) => {
                self.models = models;
                self.clamp_model_selection();
            }
            AppMessage::PullProgress(progress) => self.pull_progress = Some(progress),
            AppMessage::PullFinished { model, error } => {
                self.pull_in_progress = false;
                self.pull_progress = None;
                match error {
                    Some(err) => {
                        let text = Dict::pull_finished_error(lang, &model, &err);
                        self.status_message = Some(text.clone());
                        if let Some(ModelsModal::Pull(input)) = &mut self.model_modal {
                            input.error = Some(text);
                        }
                    }
                    None => {
                        self.status_message = Some(Dict::pull_finished_ok(lang, &model));
                        if matches!(self.model_modal, Some(ModelsModal::Pull(_))) {
                            self.model_modal = None;
                        }
                        if !self.models.iter().any(|item| item.name == model) {
                            self.models.push(ModelInfo {
                                name: model,
                                size: 0,
                                modified_at: None,
                                digest: None,
                            });
                            self.models.sort_by(|a, b| a.name.cmp(&b.name));
                            self.clamp_model_selection();
                        }
                        self.request_models_refresh();
                    }
                }
            }
            AppMessage::ModelDeleted { model, error } => match error {
                Some(err) => {
                    self.status_message =
                        Some(Dict::delete_finished_error(lang, &model, &err));
                }
                None => {
                    self.status_message = Some(Dict::delete_finished_ok(lang, &model));
                    self.models.retain(|item| item.name != model);
                    self.clamp_model_selection();
                    self.request_models_refresh();
                }
            },
            AppMessage::InstanceLog { profile_name, line } => {
                let lines = self.logs.entry(profile_name).or_default();
                lines.push(line);
                if lines.len() > 500 {
                    let excess = lines.len() - 500;
                    lines.drain(0..excess);
                }
            }
            AppMessage::Error(err) => {
                self.status_message = Some(Dict::error(lang, &err));
            }
        }
    }

    /// Тик обновления UI (зарезервировано для будущей логики).
    pub fn on_tick(&mut self) {}

    /// Выбрать предыдущую модель в списке (циклически).
    fn select_previous_model(&mut self) {
        let len = self.models.len();
        if len > 0 {
            self.model_selected = (self.model_selected + len - 1) % len;
        }
    }

    /// Выбрать следующую модель в списке (циклически).
    fn select_next_model(&mut self) {
        let len = self.models.len();
        if len > 0 {
            self.model_selected = (self.model_selected + 1) % len;
        }
    }

    /// Удержать индекс выбранной модели в пределах списка.
    fn clamp_model_selection(&mut self) {
        let len = self.models.len();
        if len == 0 {
            self.model_selected = 0;
        } else if self.model_selected >= len {
            self.model_selected = len - 1;
        }
    }

    /// Открыть модальное окно скачивания модели.
    fn open_pull_modal(&mut self) {
        let lang = self.config.language;
        if self.pull_in_progress {
            self.status_message = Some(Dict::pull_already_running(lang).to_string());
            return;
        }
        self.model_modal = Some(ModelsModal::Pull(ModelPullInput::default()));
    }

    /// Открыть подтверждение удаления выбранной модели.
    fn open_model_delete_confirm(&mut self) {
        let lang = self.config.language;
        match self.selected_model().map(|model| model.name.clone()) {
            Some(name) => {
                self.model_modal = Some(ModelsModal::Delete(ModelDeleteConfirm {
                    name,
                    focus_yes: false,
                }));
            }
            None => {
                self.status_message = Some(Dict::no_model_selected_delete(lang).to_string());
            }
        }
    }

    /// Запросить обновление списка моделей через запущенный инстанс.
    fn request_models_refresh(&self) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let lang = self.config.language;
        let supervisor = self.supervisor.clone();
        let tx = self.tx.clone();
        let manager = self.model_manager.clone();
        let models_dir = self.config.models_dir.clone();
        handle.spawn(async move {
            let sup = supervisor.lock().await;
            // Попытка получить модели через активный инстанс
            let profile = sup
                .snapshots()
                .into_iter()
                .find(|snapshot| snapshot.status.is_active())
                .and_then(|snapshot| sup.instance(&snapshot.profile_name))
                .map(|instance| instance.profile.clone());
            
            let result = if let Some(profile) = profile {
                // Если инстанс активен, получаем модели через него
                let client = OllamaClient::new(&profile.host, profile.port);
                manager.list_installed(&client).await
            } else {
                // Если нет активных инстансов, читаем из директории напрямую
                manager.list_installed_offline()
            };
            
            drop(sup);
            match result {
                Ok(models) => {
                    let _ = tx.send(AppMessage::ModelsUpdated(models));
                }
                Err(err) => {
                    // Если не удалось получить через API, попробуем прочитать директорию
                    if let Ok(entries) = std::fs::read_dir(&models_dir) {
                        let mut models = Vec::new();
                        for entry in entries.flatten() {
                            if entry.path().is_dir() {
                                let name = entry.file_name().to_string_lossy().to_string();
                                if name != "ingests" && name != "locks" {
                                    models.push(crate::ollama::ModelInfo {
                                        name: format!("{name}:latest"),
                                        size: 0,
                                        modified_at: None,
                                        digest: None,
                                    });
                                }
                            }
                        }
                        if !models.is_empty() {
                            models.sort_by(|a, b| a.name.cmp(&b.name));
                            let _ = tx.send(AppMessage::ModelsUpdated(models));
                            return;
                        }
                    }
                    let _ = tx.send(AppMessage::Error(Dict::models_list_error(
                        lang,
                        &error_detail(&err),
                    )));
                }
            }
        });
    }

    /// Запустить фоновое скачивание модели (с временным CPU-инстансом при необходимости).
    fn start_model_pull(&mut self, model: String) {
        let lang = self.config.language;
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            if let Some(ModelsModal::Pull(input)) = &mut self.model_modal {
                input.error = Some(Dict::no_async_runtime_pull(lang).to_string());
            }
            return;
        };
        self.pull_in_progress = true;
        self.pull_progress = Some(PullProgress {
            model: model.clone(),
            status: Dict::pull_model_preparing(lang).to_string(),
            ..PullProgress::default()
        });
        self.status_message = Some(Dict::pulling_model(lang, &model));

        let supervisor = self.supervisor.clone();
        let tx = self.tx.clone();
        let manager = self.model_manager.clone();
        handle.spawn(async move {
            let (progress_tx, mut progress_rx) = mpsc::unbounded_channel();
            let forward_tx = tx.clone();
            let forward = tokio::spawn(async move {
                while let Some(progress) = progress_rx.recv().await {
                    if forward_tx.send(AppMessage::PullProgress(progress)).is_err() {
                        break;
                    }
                }
            });
            let result = {
                let mut sup = supervisor.lock().await;
                manager.pull(&model, &mut sup, progress_tx).await
            };
            let _ = forward.await;
            let _ = tx.send(AppMessage::PullFinished {
                model,
                error: result.err().map(|err| error_detail(&err)),
            });
        });
    }

    /// Запустить фоновое удаление модели через запущенный инстанс.
    fn start_model_delete(&mut self, model: String) {
        let lang = self.config.language;
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.status_message =
                Some(Dict::no_async_runtime_model_delete(lang).to_string());
            return;
        };
        self.status_message = Some(Dict::deleting_model(lang, &model));

        let supervisor = self.supervisor.clone();
        let tx = self.tx.clone();
        let manager = self.model_manager.clone();
        handle.spawn(async move {
            let sup = supervisor.lock().await;
            let profile = sup
                .snapshots()
                .into_iter()
                .find(|snapshot| snapshot.status.is_active())
                .and_then(|snapshot| sup.instance(&snapshot.profile_name))
                .map(|instance| instance.profile.clone());
            let result: Result<(), String> = match profile {
                Some(profile) => {
                    let client = OllamaClient::new(&profile.host, profile.port);
                    manager
                        .delete(&model, &client)
                        .await
                        .map_err(|err| error_detail(&err))
                }
                None => Err(Dict::no_running_instance(lang).to_string()),
            };
            drop(sup);
            let _ = tx.send(AppMessage::ModelDeleted {
                model,
                error: result.err(),
            });
        });
    }

    /// Выбрать предыдущий профиль в списке (циклически).
    fn select_previous_profile(&mut self) {
        let len = self.profiles.profiles.len();
        if len > 0 {
            self.profile_selected = (self.profile_selected + len - 1) % len;
            self.reset_profile_inline();
        }
    }

    /// Выбрать следующий профиль в списке (циклически).
    fn select_next_profile(&mut self) {
        let len = self.profiles.profiles.len();
        if len > 0 {
            self.profile_selected = (self.profile_selected + 1) % len;
            self.reset_profile_inline();
        }
    }

    /// Сбросить inline-состояние правой панели при смене выбранного профиля.
    fn reset_profile_inline(&mut self) {
        self.profile_inline = None;
        self.profile_editing = false;
        self.profile_field_index = 0;
    }

    /// Выбрать предыдущий профиль на вкладке «Монитор» (циклически).
    fn select_previous_monitor(&mut self) {
        let len = self.profiles.profiles.len();
        if len == 0 {
            self.monitor_selected = 0;
            self.monitor_log_scroll = 0;
            return;
        }
        self.monitor_selected = (self.monitor_selected + len - 1) % len;
        self.monitor_log_scroll = 0;
    }

    /// Выбрать следующий профиль на вкладке «Монитор» (циклически).
    fn select_next_monitor(&mut self) {
        let len = self.profiles.profiles.len();
        if len == 0 {
            self.monitor_selected = 0;
            self.monitor_log_scroll = 0;
            return;
        }
        self.monitor_selected = (self.monitor_selected + 1) % len;
        self.monitor_log_scroll = 0;
    }

    /// Прокрутить логи выбранного инстанса вверх (к более старым строкам).
    fn scroll_monitor_logs(&mut self, delta: usize) {
        self.monitor_log_scroll = self.monitor_log_scroll.saturating_add(delta).min(10_000);
    }

    /// Прокрутить логи выбранного инстанса вниз (к свежим строкам).
    fn scroll_monitor_logs_down(&mut self, delta: usize) {
        self.monitor_log_scroll = self.monitor_log_scroll.saturating_sub(delta);
    }

    /// Удержать индекс выбора в пределах списка профилей.
    fn clamp_profile_selection(&mut self) {
        let len = self.profiles.profiles.len();
        if len == 0 {
            self.profile_selected = 0;
        } else if self.profile_selected >= len {
            self.profile_selected = len - 1;
        }
        self.clamp_monitor_selection();
    }

    /// Удержать индекс выбора на вкладке «Монитор» в пределах списка.
    fn clamp_monitor_selection(&mut self) {
        let len = self.profiles.profiles.len();
        if len == 0 {
            self.monitor_selected = 0;
            self.monitor_log_scroll = 0;
        } else if self.monitor_selected >= len {
            self.monitor_selected = len - 1;
        }
    }

    /// Запустить фоновое действие над выбранным инстансом.
    fn trigger_selected_monitor_action(&mut self, action: MonitorAction) {
        let lang = self.config.language;
        let Some(profile) = self.selected_monitor_profile().cloned() else {
            self.status_message = Some(Dict::no_profiles_for_instances(lang).to_string());
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.status_message = Some(Dict::no_async_runtime_instances(lang).to_string());
            return;
        };

        let supervisor = self.supervisor.clone();
        let tx = self.tx.clone();
        let profile_name = profile.name.clone();
        let action_label = match action {
            MonitorAction::Start => Dict::action_start_noun(lang),
            MonitorAction::Stop => Dict::action_stop_noun(lang),
            MonitorAction::Restart => Dict::action_restart_noun(lang),
        };
        self.status_message = Some(format!("{action_label}: {}", profile.name));

        handle.spawn(async move {
            let result = {
                let mut sup = supervisor.lock().await;
                match action {
                    MonitorAction::Start => sup.start(&profile).await,
                    MonitorAction::Stop => sup.stop(&profile_name).await,
                    MonitorAction::Restart => sup.restart(&profile).await,
                }
            };
            match result {
                Ok(()) => {
                    let snapshots = {
                        let mut sup = supervisor.lock().await;
                        sup.refresh().await
                    };
                    let _ = tx.send(AppMessage::InstancesUpdated(snapshots));
                }
                Err(err) => {
                    let snapshots = supervisor.lock().await.snapshots();
                    let _ = tx.send(AppMessage::InstancesUpdated(snapshots));
                    let _ = tx.send(AppMessage::Error(Dict::monitor_action_error(
                        lang,
                        action_label,
                        &profile.name,
                        &error_detail(&err),
                    )));
                }
            }
        });
    }

    /// Создать шаблонный профиль, сохранить его и сразу открыть поля для правки.
    fn create_profile_inline(&mut self) {
        let lang = self.config.language;
        let template = InstanceProfile {
            name: self.next_profile_name(),
            gpu_index: None,
            port: self.next_free_port(),
            host: self.config.default_host.clone(),
            models_dir: self.config.models_dir.clone(),
            ..Default::default()
        };
        let name = template.name.clone();
        if let Err(err) = self.profiles.upsert(template.clone()) {
            self.status_message = Some(Dict::error(lang, &error_detail(&err)));
            return;
        }
        self.save_profiles();
        self.refresh_ports();
        if let Some(index) = self
            .profile_names()
            .iter()
            .position(|item| item == &name)
        {
            self.profile_selected = index;
        }
        self.clamp_profile_selection();
        self.profile_panel_focused = true;
        self.profile_editing = true;
        self.profile_field_index = ProfileField::ALL
            .iter()
            .position(|field| *field == ProfileField::Name)
            .unwrap_or(0);
        let mut editor = ProfileEditor::for_edit(&template);
        editor.focus = self.profile_field_index;
        self.profile_inline = Some(editor);
    }

    /// Открыть подтверждение удаления выбранного профиля.
    fn open_delete_confirm(&mut self) {
        let lang = self.config.language;
        match self.selected_profile().map(|profile| profile.name.clone()) {
            Some(name) => {
                self.profile_modal = Some(ProfileModal::Delete(ProfileDeleteConfirm {
                    name,
                    focus_yes: false,
                }));
            }
            None => {
                self.status_message = Some(Dict::no_profiles_to_delete(lang).to_string());
            }
        }
    }

    /// Свободное имя для нового профиля.
    fn next_profile_name(&self) -> String {
        let mut index = self.profiles.profiles.len() + 1;
        loop {
            let candidate = format!("instance-{index}");
            if self.profiles.get(&candidate).is_none() {
                return candidate;
            }
            index += 1;
        }
    }

    /// Первый свободный порт начиная с 11434.
    fn next_free_port(&self) -> u16 {
        let mut port = 11434u32;
        while port <= u16::MAX as u32 {
            if !self
                .profiles
                .profiles
                .values()
                .any(|profile| profile.port == port as u16)
            {
                return port as u16;
            }
            port += 1;
        }
        11434
    }

    /// Сохранить изменения редактора в хранилище и на диск.
    fn apply_editor(&mut self, editor: &ProfileEditor) -> AppResult<()> {
        let lang = self.config.language;
        let profile = editor.to_profile(lang)?;
        let new_name = profile.name.clone();
        let old_name = editor.original_name.clone();

        if old_name.as_deref() != Some(new_name.as_str())
            && self.profiles.get(&new_name).is_some()
        {
            return Err(AppError::InvalidProfile(Dict::profile_name_exists(
                lang, &new_name,
            )));
        }
        if let Some((other_name, _)) = self.profiles.profiles.iter().find(|(name, other)| {
            Some(name.as_str()) != old_name.as_deref()
                && name.as_str() != new_name.as_str()
                && other.port == profile.port
        }) {
            return Err(AppError::InvalidProfile(Dict::profile_port_in_use(
                lang,
                profile.port,
                other_name,
            )));
        }

        // upsert не позволяет изменить существующий профиль, поэтому старую
        // запись временно убираем; при ошибке возвращаем её обратно.
        let previous = old_name
            .as_ref()
            .and_then(|name| self.profiles.get(name).cloned().map(|p| (name.clone(), p)));

        if let Some((previous_name, old_profile)) = previous {
            self.profiles.remove(&previous_name);
            if let Err(err) = self.profiles.upsert(profile) {
                self.profiles.profiles.insert(previous_name, old_profile);
                return Err(err);
            }
        } else {
            self.profiles.upsert(profile)?;
        }

        if let Some(index) = self
            .profile_names()
            .iter()
            .position(|name| name == &new_name)
        {
            self.profile_selected = index;
        }
        self.clamp_profile_selection();
        self.save_profiles();
        self.refresh_ports();
        Ok(())
    }

    /// Удалить профиль и сохранить хранилище.
    fn delete_profile(&mut self, name: &str) {
        self.profiles.remove(name);
        self.clamp_profile_selection();
        self.profile_panel_focused = false;
        self.reset_profile_inline();
        self.save_profiles();
        self.refresh_ports();
    }

    /// Записать профили в `config.profiles_file`.
    fn save_profiles(&mut self) {
        let lang = self.config.language;
        let path = self.config.profiles_file.clone();
        if let Some(parent) = path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                self.status_message = Some(Dict::profiles_dir_error(lang, &err.to_string()));
                return;
            }
        }
        match self.profiles.save(&path) {
            Ok(()) => self.status_message = Some(Dict::profiles_saved(lang).to_string()),
            Err(err) => {
                self.status_message = Some(Dict::profiles_save_error(lang, &error_detail(&err)));
            }
        }
    }

    /// Обработать кликабельное действие (используется мышью и будущими хоткеями).
    pub fn handle_command(&mut self, command: CommandButton) {
        match command {
            CommandButton::Tab(tab) => self.select_tab(tab),
            CommandButton::Quit => self.should_quit = true,
            CommandButton::ToggleLanguage => self.toggle_language(),
            CommandButton::MonitorStart => {
                self.trigger_selected_monitor_action(MonitorAction::Start)
            }
            CommandButton::MonitorStop => self.trigger_selected_monitor_action(MonitorAction::Stop),
            CommandButton::MonitorRestart => {
                self.trigger_selected_monitor_action(MonitorAction::Restart)
            }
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

    // Очистка осиротевших процессов по PID-файлам при старте приложения.
    {
        let supervisor = app.supervisor.clone();
        let mut sup = supervisor.lock().await;
        let cleanup = sup.cleanup_orphans().await;
        let snapshots = sup.snapshots();
        drop(sup);
        if let Err(err) = cleanup {
            let lang = app.config.language;
            app.status_message = Some(Dict::orphan_cleanup_error(lang, &error_detail(&err)));
        }
        app.instances = snapshots;
    }

    let watcher = spawn_supervisor_watcher(
        app.supervisor.clone(),
        app.tx.clone(),
        app.profile_names(),
        tick_duration,
    );

    loop {
        if app.should_quit {
            break;
        }

        let mut layout = UiLayout::default();
        if let Err(err) = terminal.draw(|frame| {
            layout = ui::draw(frame, app);
        }) {
            watcher.abort();
            return Err(AppError::Terminal(err.to_string()));
        }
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
                        watcher.abort();
                        let lang = app.config.language;
                        return Err(AppError::Terminal(Dict::terminal_read_error(
                            lang,
                            &err.to_string(),
                        )));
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

    watcher.abort();
    Ok(())
}

/// Пометить занятые порты, принадлежащие активным управляемым инстансам.
fn mark_instance_ports(ports: &mut [PortStatus], active_ports: &[u16]) {
    for port in ports {
        if port.state == PortState::Busy && active_ports.contains(&port.port) {
            port.state = PortState::BusyByInstance;
        }
    }
}

/// Вычислить новые строки лога относительно ранее отправленного хвоста.
///
/// Ищет максимальное перекрытие суффикса старого хвоста с префиксом нового;
/// если перекрытия нет (файл усечён/перезаписан), возвращает весь хвост.
fn log_delta(previous: Option<&[String]>, current: &[String]) -> Vec<String> {
    let Some(previous) = previous else {
        return current.to_vec();
    };
    if previous == current {
        return Vec::new();
    }
    let max_overlap = previous.len().min(current.len());
    let mut overlap = 0;
    for size in (1..=max_overlap).rev() {
        if previous[previous.len() - size..] == current[..size] {
            overlap = size;
            break;
        }
    }
    if overlap == 0 {
        return current.to_vec();
    }
    current[overlap..].to_vec()
}

/// Фоновая задача: периодически обновляет статусы/модели и хвосты логов.
fn spawn_supervisor_watcher(
    supervisor: Arc<Mutex<Supervisor>>,
    tx: mpsc::UnboundedSender<AppMessage>,
    initial_profiles: Vec<String>,
    interval: Duration,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval.max(Duration::from_millis(100)));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut known_profiles = initial_profiles;
        let mut sent_logs: BTreeMap<String, Vec<String>> = BTreeMap::new();

        loop {
            ticker.tick().await;

            let (snapshots, tails) = {
                let mut sup = supervisor.lock().await;
                let snapshots = sup.refresh().await;
                for snapshot in &snapshots {
                    if !known_profiles.contains(&snapshot.profile_name) {
                        known_profiles.push(snapshot.profile_name.clone());
                    }
                }
                let tails: Vec<(String, Vec<String>)> = known_profiles
                    .iter()
                    .map(|name| (name.clone(), sup.log_tail(name, 500)))
                    .collect();
                (snapshots, tails)
            };

            if tx.send(AppMessage::InstancesUpdated(snapshots)).is_err() {
                break;
            }
            for (name, lines) in tails {
                let previous = sent_logs.get(&name).map(Vec::as_slice);
                let delta = log_delta(previous, &lines);
                for line in delta {
                    if tx
                        .send(AppMessage::InstanceLog {
                            profile_name: name.clone(),
                            line,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                sent_logs.insert(name, lines);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::TempDir;
    use crate::ui::widgets::TableRowsArea;
    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;
    use ratatui::Terminal;
    use std::fs;

    /// Создать `App` с изолированными во временном каталоге конфигом и профилями.
    fn temp_app(temp: &TempDir, tx: mpsc::UnboundedSender<AppMessage>) -> App {
        temp_app_with_config(temp, temp.config(), tx)
    }

    /// Создать `App` с заданным конфигом, но сохранением строго во временный каталог.
    fn temp_app_with_config(
        temp: &TempDir,
        config: AppConfig,
        tx: mpsc::UnboundedSender<AppMessage>,
    ) -> App {
        let mut app = App::new(config, tx);
        app.config_path_override = Some(temp.config_file_path());
        app
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn left_click(column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn tab_cycles_both_directions() {
        assert_eq!(Tab::System.next(), Tab::Profiles);
        assert_eq!(Tab::Monitor.next(), Tab::System);
        assert_eq!(Tab::System.previous(), Tab::Monitor);
    }

    #[test]
    fn number_and_function_keys_switch_tabs() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);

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
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);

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

    #[test]
    fn inline_editor_captures_letters_and_global_hotkeys() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Profiles;

        app.on_key(key(KeyCode::Char('n')));
        assert!(app.profile_panel_focused);
        assert!(app.profile_editing);
        assert!(app.profile_inline.is_some());
        assert!(app.profile_modal.is_none());

        // Буквы и цифры-хоткеи попадают в поле, а не в глобальные действия.
        app.on_key(key(KeyCode::Char('q')));
        app.on_key(key(KeyCode::Char('1')));
        app.on_key(key(KeyCode::Char('2')));
        app.on_key(key(KeyCode::Char('L')));
        assert!(!app.should_quit);
        assert_eq!(app.active_tab, Tab::Profiles);

        let Some(editor) = &app.profile_inline else {
            panic!("inline-редактор должен остаться активным");
        };
        assert!(editor.value(ProfileField::Name).ends_with("q12L"));

        // Esc завершает правку и сохраняет профиль, но не выходит из приложения.
        app.on_key(key(KeyCode::Esc));
        assert!(!app.profile_editing);
        assert!(app.profile_panel_focused);
        assert!(!app.should_quit);
    }

    #[test]
    fn models_modal_captures_text_input_and_hotkeys() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Models;

        app.on_key(key(KeyCode::Char('p')));
        assert!(matches!(app.model_modal, Some(ModelsModal::Pull(_))));

        // Буквы и цифры-хоткеи попадают в поле ввода, а не в глобальные действия.
        app.on_key(key(KeyCode::Char('q')));
        app.on_key(key(KeyCode::Char('1')));
        app.on_key(key(KeyCode::Char('3')));
        assert!(!app.should_quit);
        assert_eq!(app.active_tab, Tab::Models);

        let Some(ModelsModal::Pull(input)) = &app.model_modal else {
            panic!("окно скачивания должно остаться открытым");
        };
        assert_eq!(input.input, "q13");

        app.on_key(key(KeyCode::Backspace));
        app.on_key(key(KeyCode::Esc));
        assert!(app.model_modal.is_none());
        assert!(!app.should_quit);
    }

    #[test]
    fn models_dir_hotkey_opens_modal_and_apply_updates_config() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Models;
        let original_dir = app.config.models_dir.clone();
        let custom_dir = temp.path().join("custom-models");
        let mut custom_profile =
            InstanceProfile::new("custom", 11435, custom_dir.clone());
        custom_profile.host = "127.0.0.1".to_string();
        app.profiles
            .profiles
            .insert("custom".to_string(), custom_profile);
        let mut empty_profile = InstanceProfile::new("empty", 11436, PathBuf::new());
        empty_profile.host = "127.0.0.1".to_string();
        app.profiles
            .profiles
            .insert("empty".to_string(), empty_profile);

        // Хоткей m открывает модальное окно ввода пути.
        app.on_key(key(KeyCode::Char('m')));
        let Some(ModelsModal::ModelsDir(input)) = &app.model_modal else {
            panic!("модальное окно пути должно открыться");
        };
        assert_eq!(input.input, original_dir.display().to_string());

        // Отмена по Esc не меняет конфигурацию.
        app.on_key(key(KeyCode::Esc));
        assert!(app.model_modal.is_none());
        assert_eq!(app.config.models_dir, original_dir);

        // Смена пути: открываем, вводим новый (добавляя к предзаполненному),
        // затем очищаем и вводим заново, Enter применяет.
        app.on_key(key(KeyCode::Char('m')));
        let new_dir = temp.path().join("new-models");
        let new_path_str = new_dir.display().to_string();
        
        // Очищаем предзаполненный путь через Backspace, затем вводим новый.
        for _ in 0..original_dir.display().to_string().chars().count() {
            app.on_key(key(KeyCode::Backspace));
        }
        for ch in new_path_str.chars() {
            app.on_key(key(KeyCode::Char(ch)));
        }
        app.on_key(key(KeyCode::Enter));
        assert!(app.model_modal.is_none());
        assert_eq!(app.config.models_dir, new_dir);
        assert_eq!(app.model_manager.models_dir(), new_dir);
        // Путь сохранён в config.toml.
        let saved_config: AppConfig =
            toml::from_str(&fs::read_to_string(temp.config_file_path()).unwrap()).unwrap();
        assert_eq!(saved_config.models_dir, new_dir);
        // Профили со старым или пустым путём синхронизированы, собственный путь сохранён.
        assert_eq!(
            app.profiles.get("primary").unwrap().models_dir,
            new_dir
        );
        assert_eq!(app.profiles.get("empty").unwrap().models_dir, new_dir);
        assert_eq!(
            app.profiles.get("custom").unwrap().models_dir,
            custom_dir
        );
    }

    #[test]
    fn models_selection_delete_and_pull_finish_update_state() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        let model = |name: &str, size: u64| ModelInfo {
            name: name.to_string(),
            size,
            modified_at: None,
            digest: None,
        };
        app.handle_message(AppMessage::ModelsUpdated(vec![
            model("alpha:1b", 100),
            model("beta:7b", 200),
        ]));
        app.active_tab = Tab::Models;

        app.on_key(key(KeyCode::Down));
        assert_eq!(app.model_selected, 1);
        assert_eq!(
            app.selected_model().map(|item| item.name.as_str()),
            Some("beta:7b")
        );
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.model_selected, 0);
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.model_selected, 1);

        app.on_key(key(KeyCode::Char('d')));
        let Some(ModelsModal::Delete(confirm)) = &app.model_modal else {
            panic!("подтверждение удаления не открылось");
        };
        assert_eq!(confirm.name, "beta:7b");
        app.on_key(key(KeyCode::Esc));
        assert!(app.model_modal.is_none());

        app.handle_message(AppMessage::ModelDeleted {
            model: "beta:7b".to_string(),
            error: None,
        });
        assert_eq!(app.models.len(), 1);
        assert_eq!(app.models[0].name, "alpha:1b");

        app.model_modal = Some(ModelsModal::Pull(ModelPullInput::default()));
        app.pull_in_progress = true;
        app.handle_message(AppMessage::PullFinished {
            model: "gamma:3b".to_string(),
            error: None,
        });
        assert!(!app.pull_in_progress);
        assert!(app.model_modal.is_none());
        assert!(app.models.iter().any(|item| item.name == "gamma:3b"));
    }

    #[test]
    fn inline_profile_editor_creates_updates_and_deletes_profiles() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Profiles;

        // Создание профиля: n добавляет шаблон и открывает inline-правку имени.
        app.on_key(key(KeyCode::Char('n')));
        assert!(app.profile_panel_focused);
        assert!(app.profile_editing);
        assert_eq!(
            app.profile_inline.as_ref().map(|editor| editor.focused_field()),
            Some(ProfileField::Name)
        );
        let Some(editor) = app.profile_inline.as_mut() else {
            panic!("inline-редактор не открылся");
        };
        editor.set_value(ProfileField::Name, "second");
        editor.set_value(ProfileField::Gpu, "1");
        editor.set_value(ProfileField::Port, "11435");
        editor.set_value(ProfileField::ContextLength, "8192");
        editor.set_value(ProfileField::KvCacheType, "q8_0");
        editor.set_value(ProfileField::FlashAttention, "true");
        app.on_key(key(KeyCode::Enter));
        assert!(!app.profile_editing);

        let saved = ProfileStore::load(&app.config.profiles_file).unwrap();
        let created = saved.get("second").expect("профиль должен сохраниться");
        assert_eq!(created.gpu_index, Some(1));
        assert_eq!(created.port, 11435);
        assert_eq!(created.context_length, Some(8192));
        assert_eq!(created.kv_cache_type, Some(KvCacheType::Q8_0));
        assert_eq!(created.flash_attention, Some(true));
        assert!(
            app.system
                .ports
                .iter()
                .any(|port| port.port == 11435
                    && port.profiles == vec!["second".to_string()]),
            "новый порт профиля должен появиться на вкладке «Система»"
        );

        // Редактирование выбранного профиля с переименованием и сменой порта.
        app.on_key(key(KeyCode::Enter));
        assert!(app.profile_editing);
        for _ in 0.."second".len() {
            app.on_key(key(KeyCode::Backspace));
        }
        for ch in "renamed".chars() {
            app.on_key(key(KeyCode::Char(ch)));
        }
        app.on_key(key(KeyCode::Enter));
        assert!(!app.profile_editing);

        // Поле «Порт» идёт после «Имя», «GPU» и «OLLAMA_HOST».
        app.on_key(key(KeyCode::Down));
        app.on_key(key(KeyCode::Down));
        app.on_key(key(KeyCode::Down));
        assert_eq!(
            app.profile_inline.as_ref().map(|editor| editor.focused_field()),
            Some(ProfileField::Port)
        );
        app.on_key(key(KeyCode::Enter));
        for _ in 0.."11435".len() {
            app.on_key(key(KeyCode::Backspace));
        }
        for ch in "11436".chars() {
            app.on_key(key(KeyCode::Char(ch)));
        }
        app.on_key(key(KeyCode::Enter));
        assert!(!app.profile_editing);

        let saved = ProfileStore::load(&app.config.profiles_file).unwrap();
        assert!(saved.get("second").is_none());
        let renamed = saved
            .get("renamed")
            .expect("профиль должен переименоваться");
        assert_eq!(renamed.port, 11436);
        assert_eq!(renamed.context_length, Some(8192));

        // Удаление: сначала отмена, затем подтверждение.
        app.on_key(key(KeyCode::Char('d')));
        assert!(matches!(app.profile_modal, Some(ProfileModal::Delete(_))));
        app.on_key(key(KeyCode::Char('n')));
        assert!(app.profile_modal.is_none());
        assert!(app.profiles.get("renamed").is_some());

        app.on_key(key(KeyCode::Char('d')));
        app.on_key(key(KeyCode::Char('y')));
        assert!(app.profile_modal.is_none());
        assert!(app.profiles.get("renamed").is_none());

        let saved = ProfileStore::load(&app.config.profiles_file).unwrap();
        assert!(saved.get("renamed").is_none());
        assert!(saved.get("primary").is_some());
        assert!(
            !app.system.ports.iter().any(|port| port.port == 11436),
            "удалённый порт должен исчезнуть из диагностики"
        );
    }

    #[test]
    fn language_toggle_key_switches_and_saves_config() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut config = temp.config();
        config.language = Language::En;
        let config_path = temp.config_file_path();
        let mut app = temp_app_with_config(&temp, config, tx);

        app.on_key(key(KeyCode::Char('l')));
        assert_eq!(app.config.language, Language::Ru);
        let saved: AppConfig =
            toml::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
        assert_eq!(saved.language, Language::Ru);

        app.on_key(key(KeyCode::Char('L')));
        assert_eq!(app.config.language, Language::En);

        app.on_key(key(KeyCode::Char('д')));
        assert_eq!(app.config.language, Language::Ru);
    }

    #[test]
    fn language_toggle_is_ignored_in_text_input_modals() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut config = temp.config();
        config.language = Language::En;
        let mut app = temp_app_with_config(&temp, config, tx);
        app.active_tab = Tab::Profiles;

        // Inline-правка профиля — текстовый ввод: `l` попадает в поле.
        app.on_key(key(KeyCode::Char('n')));
        app.on_key(key(KeyCode::Char('l')));
        assert_eq!(app.config.language, Language::En);
        assert!(app.profile_editing);
        let Some(editor) = &app.profile_inline else {
            panic!("inline-редактор должен остаться активным");
        };
        assert!(editor.value(ProfileField::Name).ends_with('l'));
        app.on_key(key(KeyCode::Esc));
        assert!(!app.profile_editing);

        // Скачивание модели — текстовый ввод.
        app.active_tab = Tab::Models;
        app.on_key(key(KeyCode::Char('p')));
        app.on_key(key(KeyCode::Char('l')));
        assert_eq!(app.config.language, Language::En);
        let Some(ModelsModal::Pull(input)) = &app.model_modal else {
            panic!("окно скачивания должно остаться открытым");
        };
        assert_eq!(input.input, "l");
        app.on_key(key(KeyCode::Esc));

        // Смена папки моделей — текстовый ввод.
        app.on_key(key(KeyCode::Char('m')));
        app.on_key(key(KeyCode::Char('l')));
        assert_eq!(app.config.language, Language::En);
        app.on_key(key(KeyCode::Esc));
        assert!(app.model_modal.is_none());

        // Подтверждение удаления не является текстовым вводом: язык переключается.
        app.handle_message(AppMessage::ModelsUpdated(vec![ModelInfo {
            name: "alpha:1b".to_string(),
            size: 0,
            modified_at: None,
            digest: None,
        }]));
        app.on_key(key(KeyCode::Char('d')));
        assert!(matches!(app.model_modal, Some(ModelsModal::Delete(_))));
        app.on_key(key(KeyCode::Char('l')));
        assert_eq!(app.config.language, Language::Ru);
        assert!(matches!(app.model_modal, Some(ModelsModal::Delete(_))));

        // В подтверждении удаления `д` — это «да», а не переключатель языка.
        app.on_key(key(KeyCode::Char('д')));
        assert_eq!(app.config.language, Language::Ru);
        assert!(app.model_modal.is_none());
    }

    #[test]
    fn mark_instance_ports_distinguishes_managed_and_external() {
        let mut ports = vec![
            PortStatus {
                host: "127.0.0.1".to_string(),
                port: 11434,
                profiles: vec!["primary".to_string()],
                state: PortState::Busy,
            },
            PortStatus {
                host: "127.0.0.1".to_string(),
                port: 11435,
                profiles: vec!["second".to_string()],
                state: PortState::Busy,
            },
        ];
        mark_instance_ports(&mut ports, &[11434]);
        assert_eq!(ports[0].state, PortState::BusyByInstance);
        assert_eq!(ports[1].state, PortState::Busy);
    }

    #[test]
    fn invalid_inline_input_keeps_editing() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Profiles;

        app.on_key(key(KeyCode::Char('n')));
        let Some(editor) = app.profile_inline.as_mut() else {
            panic!("inline-редактор не открылся");
        };
        editor.set_value(ProfileField::Name, "broken");
        editor.set_value(ProfileField::Port, "не-число");
        app.on_key(key(KeyCode::Enter));

        assert!(app.profile_editing);
        let Some(editor) = &app.profile_inline else {
            panic!("inline-редактор должен остаться активным");
        };
        assert!(editor.error.is_some());
        assert!(!app.should_quit);

        let Some(editor) = app.profile_inline.as_mut() else {
            panic!("inline-редактор не открылся");
        };
        editor.set_value(ProfileField::Port, "11435");
        app.on_key(key(KeyCode::Enter));
        assert!(!app.profile_editing);
        assert!(!app.should_quit);
    }

    #[test]
    fn duplicate_port_is_rejected_by_inline_editor() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Profiles;

        app.on_key(key(KeyCode::Char('n')));
        let Some(editor) = app.profile_inline.as_mut() else {
            panic!("inline-редактор не открылся");
        };
        editor.set_value(ProfileField::Name, "duplicate");
        editor.set_value(ProfileField::Port, "11434");
        app.on_key(key(KeyCode::Enter));

        assert!(app.profile_editing);
        let Some(editor) = &app.profile_inline else {
            panic!("inline-редактор должен остаться активным");
        };
        let error = editor.error.as_deref().unwrap_or_default();
        assert!(
            error.contains("used") || error.contains("занят"),
            "неожиданная ошибка: {error}"
        );
    }

    #[test]
    fn profile_panel_focus_navigation_and_mouse_clicks() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Profiles;

        // → переводит фокус на правую панель, ↑/↓ выбирают поле.
        app.on_key(key(KeyCode::Right));
        assert!(app.profile_panel_focused);
        assert_eq!(app.profile_field_index, 0);
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.profile_field_index, 1);
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.profile_field_index, 0);
        app.on_key(key(KeyCode::Left));
        assert!(!app.profile_panel_focused);
        assert!(app.profile_inline.is_none());

        // Клик по правой карточке и конкретному полю переключает фокус.
        app.layout.profile_details = Some(Rect::new(40, 3, 40, 20));
        app.layout.profile_fields = vec![
            (ProfileField::Name, Rect::new(42, 4, 36, 1)),
            (ProfileField::Port, Rect::new(42, 7, 36, 1)),
        ];
        app.on_mouse(left_click(60, 12));
        assert!(app.profile_panel_focused);
        assert_eq!(app.profile_field_index, 0);

        app.on_key(key(KeyCode::Left));
        assert!(!app.profile_panel_focused);
        app.on_mouse(left_click(50, 7));
        assert!(app.profile_panel_focused);
        assert_eq!(
            app.selected_profile_field(),
            Some(ProfileField::Port)
        );

        // Пробел на Flash attention переключает значение и включает правку.
        app.profile_field_index = ProfileField::ALL
            .iter()
            .position(|field| *field == ProfileField::FlashAttention)
            .unwrap_or(0);
        app.on_key(key(KeyCode::Char(' ')));
        assert!(app.profile_editing);
        let Some(editor) = &app.profile_inline else {
            panic!("inline-редактор не открылся");
        };
        assert_eq!(editor.value(ProfileField::FlashAttention), "true");
        app.on_key(key(KeyCode::Enter));
        assert!(!app.profile_editing);
        let saved = ProfileStore::load(&app.config.profiles_file).unwrap();
        assert_eq!(
            saved.get("primary").and_then(|profile| profile.flash_attention),
            Some(true)
        );
    }

    #[test]
    fn monitor_selection_and_log_scroll_keys() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.profiles
            .upsert(InstanceProfile::new(
                "second",
                11435,
                temp.path().join("models"),
            ))
            .unwrap();
        app.active_tab = Tab::Monitor;

        assert_eq!(app.monitor_selected, 0);
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.monitor_selected, 1);
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.monitor_selected, 0);

        app.on_key(key(KeyCode::PageUp));
        assert_eq!(app.monitor_log_scroll, 10);
        app.on_key(key(KeyCode::PageDown));
        assert_eq!(app.monitor_log_scroll, 0);
        app.on_key(key(KeyCode::PageUp));
        app.on_key(key(KeyCode::Home));
        assert_eq!(app.monitor_log_scroll, 0);

        app.on_key(key(KeyCode::Down));
        assert_eq!(app.monitor_selected, 1);
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.monitor_selected, 0);
        assert_eq!(app.monitor_log_scroll, 0);
    }

    #[test]
    fn mouse_click_selects_table_rows_with_scroll_and_ignores_header_and_borders() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);

        // Внутренняя область: заголовок на y=4, строки данных с y=5.
        let inner = Rect::new(1, 4, 40, 6);

        // Профили: клик по заголовку и рамке игнорируется, по строке — выбирает.
        app.active_tab = Tab::Profiles;
        app.profile_selected = 0;
        app.layout.profile_table = Some(TableRowsArea::new(inner, 1, 0, 3));
        app.on_mouse(left_click(1, 4));
        assert_eq!(app.profile_selected, 0);
        app.on_mouse(left_click(0, 5));
        assert_eq!(app.profile_selected, 0);
        app.on_mouse(left_click(1, 6));
        assert_eq!(app.profile_selected, 1);

        // Модели: учитывается смещение прокрутки TableState::offset().
        app.active_tab = Tab::Models;
        app.layout.models_table = Some(TableRowsArea::new(inner, 1, 2, 5));
        app.on_mouse(left_click(2, 5));
        assert_eq!(app.model_selected, 2);
        app.on_mouse(left_click(2, 7));
        assert_eq!(app.model_selected, 4);
        // Ниже последней строки данных выбор не меняется.
        app.on_mouse(left_click(2, 8));
        assert_eq!(app.model_selected, 4);

        // Монитор: клик выбирает строку и сбрасывает прокрутку логов.
        app.active_tab = Tab::Monitor;
        app.monitor_selected = 0;
        app.monitor_log_scroll = 15;
        app.layout.monitor_table = Some(TableRowsArea::new(inner, 1, 1, 4));
        app.on_mouse(left_click(2, 5));
        assert_eq!(app.monitor_selected, 1);
        assert_eq!(app.monitor_log_scroll, 0);

        // При открытом модальном окне клики по таблице не обрабатываются.
        app.model_modal = Some(ModelsModal::Pull(ModelPullInput::default()));
        app.on_mouse(left_click(2, 6));
        assert_eq!(app.monitor_selected, 1);
    }

    #[test]
    fn update_layout_persists_table_scroll_offsets() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        let rows = TableRowsArea::new(Rect::new(0, 1, 10, 5), 1, 4, 20);
        app.update_layout(UiLayout {
            profile_table: Some(rows),
            ..Default::default()
        });
        assert_eq!(app.profile_table_offset, 4);
        assert_eq!(app.model_table_offset, 0);
        assert_eq!(app.monitor_table_offset, 0);
        assert_eq!(app.layout.profile_table, Some(rows));
    }

    #[test]
    fn ui_draw_exposes_table_rows_area_on_all_three_tabs() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.models.push(ModelInfo {
            name: "alpha:1b".to_string(),
            size: 0,
            modified_at: None,
            digest: None,
        });

        let backend = TestBackend::new(80, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        for tab in [Tab::Profiles, Tab::Models, Tab::Monitor] {
            app.active_tab = tab;
            let mut layout = UiLayout::default();
            terminal
                .draw(|frame| {
                    layout = ui::draw(frame, &app);
                })
                .unwrap();
            let rows = match tab {
                Tab::Profiles => layout.profile_table,
                Tab::Models => layout.models_table,
                Tab::Monitor => layout.monitor_table,
                Tab::System => unreachable!("вкладка «Система» не имеет таблицы"),
            }
            .unwrap_or_else(|| panic!("нет области строк таблицы для {tab:?}"));
            assert!(rows.area.height > 0, "пустая область строк для {tab:?}");
            assert_eq!(rows.len, 1);
            // Клик по первой видимой строке даёт индекс 0.
            assert_eq!(rows.index_at(rows.area.x, rows.area.y), Some(0));
            // Клик по заголовку (строкой выше области данных) не выбирает строку.
            assert_eq!(rows.index_at(rows.area.x, rows.area.y - 1), None);
        }
    }

    #[test]
    fn right_mouse_click_does_not_select_table_row() {
        let temp = TempDir::new();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = temp_app(&temp, tx);
        app.active_tab = Tab::Profiles;
        app.profile_selected = 0;
        app.layout.profile_table = Some(TableRowsArea::new(
            Rect::new(1, 4, 40, 6),
            1,
            0,
            3,
        ));
        app.on_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 1,
            row: 6,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.profile_selected, 0);
    }

    #[test]
    fn log_delta_detects_appends_and_truncation() {
        let first = vec!["a".to_string(), "b".to_string()];
        assert_eq!(
            log_delta(None, &first),
            vec!["a".to_string(), "b".to_string()]
        );

        let second = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(log_delta(Some(&first), &second), vec!["c".to_string()]);
        assert!(log_delta(Some(&second), &second).is_empty());

        // Сдвиг окна из 500 строк: уходит старая строка, приходит новая.
        let prev: Vec<String> = (0..500).map(|i| i.to_string()).collect();
        let cur: Vec<String> = (1..501).map(|i| i.to_string()).collect();
        assert_eq!(log_delta(Some(&prev), &cur), vec!["500".to_string()]);

        // Файл перезаписан — возвращается весь новый хвост.
        let reset = vec!["x".to_string()];
        assert_eq!(log_delta(Some(&cur), &reset), vec!["x".to_string()]);
    }
}
