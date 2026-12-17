//! Общие типы ошибок приложения.
//!
//! Библиотечные модули возвращают `AppResult<T>`; в `main.rs` ошибка
//! преобразуется в `anyhow::Error` через `?`.

use thiserror::Error;

/// Ошибки утилиты `ollama-manager`.
#[derive(Debug, Error)]
pub enum AppError {
    /// Ошибка ввода-вывода (конфиги, логи, PID-файлы).
    #[error("ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),

    /// Ошибка сериализации/десериализации TOML.
    #[error("ошибка TOML: {0}")]
    TomlDeserialize(#[from] toml::de::Error),

    /// Ошибка сериализации TOML.
    #[error("ошибка сериализации TOML: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    /// Ошибка HTTP/сети при обращении к Ollama.
    #[error("ошибка HTTP: {0}")]
    Http(#[from] reqwest::Error),

    /// Ошибка работы с терминалом.
    #[error("ошибка терминала: {0}")]
    Terminal(String),

    /// Ошибка NVML/GPU.
    #[error("ошибка GPU: {0}")]
    Gpu(String),

    /// Ошибка валидации профиля.
    #[error("некорректный профиль: {0}")]
    InvalidProfile(String),

    /// Функциональность ещё не реализована (заглушка каркаса).
    #[error("функциональность не реализована: {0}")]
    NotImplemented(&'static str),
}

/// Результат с ошибкой приложения.
pub type AppResult<T> = Result<T, AppError>;
