//! Управление моделями: список, скачивание, удаление, свободное место на диске.

use std::path::{Path, PathBuf};

use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};
use crate::ollama::{ModelInfo, OllamaClient, PullProgress};

/// Информация о дисковом пространстве папки моделей.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiskSpace {
    /// Всего байт.
    pub total_bytes: u64,
    /// Свободно байт.
    pub available_bytes: u64,
    /// Занято байт.
    pub used_bytes: u64,
}

/// Менеджер моделей и общей папки `OLLAMA_MODELS`.
#[derive(Debug, Clone)]
pub struct ModelManager {
    models_dir: PathBuf,
}

impl ModelManager {
    /// Создать менеджер для общей папки моделей.
    pub fn new(models_dir: PathBuf) -> Self {
        Self { models_dir }
    }

    /// Путь к папке моделей.
    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    /// Свободное место на диске под папкой моделей (заглушка каркаса).
    pub fn disk_space(&self) -> AppResult<DiskSpace> {
        tracing::debug!("models::disk_space: заглушка каркаса");
        Ok(DiskSpace::default())
    }

    /// Хватает ли свободного места под модель размера `required_bytes`.
    pub fn ensure_space_for(&self, required_bytes: u64) -> AppResult<bool> {
        let space = self.disk_space()?;
        Ok(space.available_bytes >= required_bytes)
    }

    /// Список установленных моделей (заглушка каркаса).
    pub fn list_installed(&self) -> AppResult<Vec<ModelInfo>> {
        Ok(Vec::new())
    }

    /// Скачать модель через `/api/pull` (заглушка; при отсутствии инстансов
    /// будет временно подниматься CPU-only инстанс).
    pub async fn pull(
        &self,
        _model: &str,
        _client: &OllamaClient,
        _progress: mpsc::UnboundedSender<PullProgress>,
    ) -> AppResult<()> {
        Err(AppError::NotImplemented("ModelManager::pull"))
    }

    /// Удалить модель (заглушка; в UI — с подтверждением).
    pub async fn delete(&self, _model: &str, _client: &OllamaClient) -> AppResult<()> {
        Err(AppError::NotImplemented("ModelManager::delete"))
    }
}
