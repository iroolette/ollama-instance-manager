//! Управление моделями: список, скачивание, удаление, свободное место на диске.

use std::io;
use std::path::{Path, PathBuf};

use nix::sys::statvfs::statvfs;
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

impl DiskSpace {
    /// Процент занятого места (0..=100).
    pub fn usage_percent(&self) -> u16 {
        if self.total_bytes == 0 {
            return 0;
        }
        let percent = (self.used_bytes as u128 * 100) / self.total_bytes as u128;
        percent.min(100) as u16
    }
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

    /// Свободное место на диске под папкой моделей (через `statvfs`).
    ///
    /// Если папка моделей ещё не создана, используется ближайший существующий
    /// родительский каталог.
    pub fn disk_space(&self) -> AppResult<DiskSpace> {
        let target = existing_ancestor(&self.models_dir);
        let stats = statvfs(target).map_err(|err| {
            io::Error::new(
                io::ErrorKind::Other,
                format!("statvfs {}: {err}", target.display()),
            )
        })?;

        let unit = if stats.fragment_size() > 0 {
            stats.fragment_size() as u64
        } else {
            stats.block_size() as u64
        };
        let total_blocks = stats.blocks() as u64;
        let free_blocks = stats.blocks_free() as u64;
        let avail_blocks = stats.blocks_available() as u64;

        let total_bytes = total_blocks.saturating_mul(unit);
        let available_bytes = avail_blocks.saturating_mul(unit).min(total_bytes);
        let used_bytes = total_blocks
            .saturating_sub(free_blocks)
            .saturating_mul(unit)
            .min(total_bytes);

        Ok(DiskSpace {
            total_bytes,
            available_bytes,
            used_bytes,
        })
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

fn existing_ancestor(path: &Path) -> &Path {
    let mut current = path;
    loop {
        if current.exists() {
            return current;
        }
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() && parent != current => current = parent,
            _ => return Path::new("/"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_space_usage_percent_handles_zero_and_bounds() {
        let empty = DiskSpace::default();
        assert_eq!(empty.usage_percent(), 0);

        let half = DiskSpace {
            total_bytes: 1000,
            available_bytes: 500,
            used_bytes: 500,
        };
        assert_eq!(half.usage_percent(), 50);

        let overflow = DiskSpace {
            total_bytes: 100,
            available_bytes: 0,
            used_bytes: 200,
        };
        assert_eq!(overflow.usage_percent(), 100);
    }

    #[test]
    fn disk_space_reads_existing_directory() {
        let dir = std::env::temp_dir();
        let manager = ModelManager::new(dir);
        let space = manager.disk_space().expect("statvfs должен работать");
        assert!(space.total_bytes > 0);
        assert!(space.available_bytes <= space.total_bytes);
        assert!(space.used_bytes <= space.total_bytes);
    }
}
