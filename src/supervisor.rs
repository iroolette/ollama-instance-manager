//! Жизненный цикл дочерних процессов `ollama serve`: PID, логи, SIGTERM/SIGKILL.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::config::AppConfig;
use crate::error::{AppError, AppResult};
use crate::ollama::LoadedModel;
use crate::profiles::InstanceProfile;

/// Статус управляемого инстанса.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerStatus {
    /// Процесс не запущен.
    Stopped,
    /// Процесс запущен, ожидается готовность `/api/version`.
    Starting,
    /// Инстанс готов и отвечает на запросы.
    Running,
    /// Отправлен сигнал остановки, процесс завершается.
    Stopping,
    /// Ошибка запуска/остановки/работы.
    Error(String),
}

impl ServerStatus {
    /// Человекочитаемая метка статуса для UI.
    pub fn label(&self) -> &str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Error(_) => "error",
        }
    }

    /// Является ли инстанс активным (запускается/работает/останавливается).
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping)
    }
}

/// Снимок состояния инстанса для отображения и сообщений монитора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceSnapshot {
    /// Имя профиля.
    pub profile_name: String,
    /// Текущий статус.
    pub status: ServerStatus,
    /// PID дочернего процесса, если запущен.
    pub pid: Option<u32>,
    /// Загруженные модели из `/api/ps`.
    pub loaded_models: Vec<LoadedModel>,
    /// Последняя ошибка (если была).
    pub last_error: Option<String>,
}

/// Запись о запущенном/известном инстансе.
#[derive(Debug, Clone)]
pub struct ManagedInstance {
    /// Профиль инстанса.
    pub profile: InstanceProfile,
    /// Текущий статус.
    pub status: ServerStatus,
    /// PID дочернего процесса.
    pub pid: Option<u32>,
    /// Файл логов процесса.
    pub log_path: PathBuf,
    /// Загруженные модели.
    pub loaded_models: Vec<LoadedModel>,
}

impl ManagedInstance {
    /// Преобразовать в снимок для UI/канала сообщений.
    pub fn snapshot(&self) -> InstanceSnapshot {
        InstanceSnapshot {
            profile_name: self.profile.name.clone(),
            status: self.status.clone(),
            pid: self.pid,
            loaded_models: self.loaded_models.clone(),
            last_error: match &self.status {
                ServerStatus::Error(msg) => Some(msg.clone()),
                _ => None,
            },
        }
    }
}

/// Супервизор дочерних процессов Ollama.
///
/// Ответственность: запуск `ollama serve`, ожидание `/api/version`,
/// запись PID/логов, SIGTERM → SIGKILL, очистка осиротевших процессов.
#[derive(Debug, Default)]
pub struct Supervisor {
    instances: BTreeMap<String, ManagedInstance>,
}

impl Supervisor {
    /// Создать супервизор с путями из конфигурации.
    pub fn new(_config: &AppConfig) -> Self {
        Self::default()
    }

    /// Список снимков всех известных инстансов.
    pub fn snapshots(&self) -> Vec<InstanceSnapshot> {
        self.instances
            .values()
            .map(ManagedInstance::snapshot)
            .collect()
    }

    /// Получить инстанс по имени профиля.
    pub fn instance(&self, profile_name: &str) -> Option<&ManagedInstance> {
        self.instances.get(profile_name)
    }

    /// Запустить инстанс по профилю (заглушка каркаса).
    pub async fn start(&mut self, _profile: &InstanceProfile) -> AppResult<()> {
        Err(AppError::NotImplemented("Supervisor::start"))
    }

    /// Остановить инстанс: SIGTERM, затем SIGKILL при необходимости (заглушка).
    pub async fn stop(&mut self, _profile_name: &str) -> AppResult<()> {
        // Сигналы nix будут использованы здесь: SIGTERM, затем SIGKILL.
        let _ = nix::sys::signal::Signal::SIGTERM;
        Err(AppError::NotImplemented("Supervisor::stop"))
    }

    /// Перезапустить инстанс (заглушка).
    pub async fn restart(&mut self, _profile: &InstanceProfile) -> AppResult<()> {
        Err(AppError::NotImplemented("Supervisor::restart"))
    }

    /// Выгрузить модель из инстанса (заглушка).
    pub async fn unload_model(&mut self, _profile_name: &str, _model: &str) -> AppResult<()> {
        Err(AppError::NotImplemented("Supervisor::unload_model"))
    }

    /// Проверить и остановить осиротевшие процессы при старте (заглушка).
    pub async fn cleanup_orphans(&mut self) -> AppResult<()> {
        Ok(())
    }

    /// Вернуть последние строки лога инстанса.
    pub fn log_tail(&self, _profile_name: &str, _lines: usize) -> Vec<String> {
        Vec::new()
    }
}
