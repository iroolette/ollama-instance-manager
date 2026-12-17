//! Пути, TOML-конфигурация и настройки приложения.

use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Настройки приложения `ollama-manager`.
///
/// Загружаются из `~/.config/ollama-manager/config.toml` (Linux).
/// Отсутствие файла допустимо — используются значения по умолчанию.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppConfig {
    /// Общая папка моделей (`OLLAMA_MODELS`) для всех инстансов.
    pub models_dir: PathBuf,
    /// Каталог состояния: PID-файлы, логи инстансов.
    pub state_dir: PathBuf,
    /// Файл с профилями инстансов (TOML).
    pub profiles_file: PathBuf,
    /// Лог-файл утилиты (единственный вывод tracing).
    pub log_file: PathBuf,
    /// Период обновления UI и опроса мониторинга, мс.
    pub refresh_interval_ms: u64,
    /// Имя бинарника `ollama` (ищется в `PATH`).
    pub ollama_binary: String,
    /// Хост по умолчанию для `OLLAMA_HOST`.
    pub default_host: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        let dirs = default_project_dirs();
        let config_dir = dirs
            .as_ref()
            .map(|d| d.config_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".ollama-manager/config"));
        let data_dir = dirs
            .as_ref()
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".ollama-manager/data"));

        Self {
            models_dir: data_dir.join("models"),
            state_dir: data_dir.join("run"),
            profiles_file: config_dir.join("profiles.toml"),
            log_file: config_dir.join("ollama-manager.log"),
            refresh_interval_ms: 1000,
            ollama_binary: "ollama".to_string(),
            default_host: "127.0.0.1".to_string(),
        }
    }
}

impl AppConfig {
    /// Путь к основному файлу конфигурации.
    pub fn config_file_path() -> PathBuf {
        default_project_dirs()
            .map(|d| d.config_dir().join("config.toml"))
            .unwrap_or_else(|| PathBuf::from(".ollama-manager/config/config.toml"))
    }

    /// Загрузить конфигурацию; при отсутствии файла вернуть `Default`.
    pub fn load() -> AppResult<Self> {
        let path = Self::config_file_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let contents = std::fs::read_to_string(&path)?;
        let config: Self = toml::from_str(&contents)?;
        Ok(config)
    }

    /// Сохранить конфигурацию в TOML.
    pub fn save(&self) -> AppResult<()> {
        let path = Self::config_file_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let contents = toml::to_string_pretty(self)?;
        std::fs::write(path, contents)?;
        Ok(())
    }

    /// Каталог логов инстансов.
    pub fn instance_logs_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    /// Каталог PID-файлов.
    pub fn pid_dir(&self) -> PathBuf {
        self.state_dir.join("pids")
    }

    /// Убедиться, что рабочие каталоги существуют.
    pub fn ensure_dirs(&self) -> AppResult<()> {
        for dir in [
            self.models_dir.as_path(),
            self.instance_logs_dir().as_path(),
            self.pid_dir().as_path(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        if let Some(parent) = self.log_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(())
    }
}

fn default_project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("dev", "ollama-manager", "ollama-manager")
}
