//! HTTP-клиент Ollama: version, tags, ps, pull.

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};

/// Загруженная модель из `/api/ps`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoadedModel {
    /// Полное имя модели (например, `qwen3:8b`).
    pub name: String,
    /// Объём в VRAM, байты (`size_vram`).
    #[serde(default)]
    pub size_vram: u64,
    /// Время истечения (`expires_at`), как возвращает Ollama.
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// Модель из `/api/tags` (установленная модель).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    /// Полное имя модели.
    pub name: String,
    /// Размер на диске, байты.
    #[serde(default)]
    pub size: u64,
    /// Дата изменения (ISO-строка Ollama).
    #[serde(default)]
    pub modified_at: Option<String>,
    /// Digest модели.
    #[serde(default)]
    pub digest: Option<String>,
}

/// Прогресс скачивания модели через `/api/pull`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PullProgress {
    /// Имя скачиваемой модели.
    pub model: String,
    /// Текущий статус от Ollama (`pulling manifest`, `downloading`, ...).
    pub status: String,
    /// Digest текущего слоя.
    pub digest: Option<String>,
    /// Всего байт в текущем слое.
    pub total: Option<u64>,
    /// Скачано байт в текущем слое.
    pub completed: Option<u64>,
}

impl PullProgress {
    /// Процент завершения текущего слоя (0..=100).
    pub fn percent(&self) -> u16 {
        match (self.completed, self.total) {
            (Some(done), Some(total)) if total > 0 => {
                ((done as u128 * 100) / total as u128).min(100) as u16
            }
            _ => 0,
        }
    }
}

/// Асинхронный HTTP-клиент к одному инстансу Ollama.
#[derive(Debug, Clone)]
pub struct OllamaClient {
    base_url: String,
    http: reqwest::Client,
}

impl OllamaClient {
    /// Создать клиент для `http://{host}:{port}`.
    pub fn new(host: &str, port: u16) -> Self {
        Self {
            base_url: format!("http://{host}:{port}"),
            http: reqwest::Client::new(),
        }
    }

    /// Базовый URL инстанса.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// `GET /api/version` → строка версии.
    ///
    /// Заглушка каркаса: сетевой вызов не выполняется.
    pub async fn version(&self) -> AppResult<String> {
        let _ = &self.http;
        tracing::debug!("ollama::version: заглушка каркаса");
        Ok(String::new())
    }

    /// `GET /api/tags` → список установленных моделей.
    ///
    /// Заглушка каркаса: сетевой вызов не выполняется.
    pub async fn tags(&self) -> AppResult<Vec<ModelInfo>> {
        tracing::debug!("ollama::tags: заглушка каркаса");
        Ok(Vec::new())
    }

    /// `GET /api/ps` → список загруженных моделей.
    ///
    /// Заглушка каркаса: сетевой вызов не выполняется.
    pub async fn ps(&self) -> AppResult<Vec<LoadedModel>> {
        tracing::debug!("ollama::ps: заглушка каркаса");
        Ok(Vec::new())
    }

    /// `POST /api/pull` с потоковой передачей прогресса в канал.
    ///
    /// Заглушка каркаса: будет реализовано на этапе `ollama`.
    pub async fn pull(
        &self,
        _model: &str,
        _progress: mpsc::UnboundedSender<PullProgress>,
    ) -> AppResult<()> {
        Err(AppError::NotImplemented("OllamaClient::pull"))
    }
}
