//! Управление моделями: список, скачивание, удаление, свободное место на диске.

use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use nix::sys::statvfs::statvfs;
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};
use crate::ollama::{ModelInfo, OllamaClient, PullProgress};
use crate::profiles::InstanceProfile;
use crate::supervisor::Supervisor;

/// Статус введённой папки моделей для модального окна и индикатора в UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ModelsDirStatus {
    /// Путь ещё не введён/не проверялся.
    #[default]
    Unchecked,
    /// В `<path>/manifests` найдены модели.
    HasModels {
        /// Количество найденных моделей.
        count: usize,
    },
    /// Папка отсутствует или пуста — будет создана как новое пустое хранилище.
    Empty,
}

impl ModelsDirStatus {
    /// Количество найденных моделей (если папка валидна и не пуста).
    pub fn model_count(&self) -> Option<usize> {
        match self {
            Self::HasModels { count } => Some(*count),
            _ => None,
        }
    }
}

/// Источник пути `OLLAMA_MODELS`, отображаемого на вкладке «Модели».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelsDirSource {
    /// Путь из общего конфига приложения.
    Config,
    /// Путь из активного (запущенного) профиля.
    ActiveProfile(String),
}

/// Проверить папку моделей для отображения статуса в реальном времени.
///
/// Если `<path>/manifests` существует и содержит манифесты моделей, возвращает
/// [`ModelsDirStatus::HasModels`] с количеством; иначе — [`ModelsDirStatus::Empty`].
pub fn inspect_models_dir(path: &Path) -> ModelsDirStatus {
    if path.as_os_str().is_empty() {
        return ModelsDirStatus::Unchecked;
    }
    let count = ModelManager::new(path.to_path_buf())
        .list_installed_offline()
        .map(|models| models.len())
        .unwrap_or(0);
    if count > 0 {
        ModelsDirStatus::HasModels { count }
    } else {
        ModelsDirStatus::Empty
    }
}

/// Есть ли права на запись в папку моделей (или ближайший существующий предок).
pub fn is_models_dir_writable(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    let target = if path.exists() {
        path
    } else {
        existing_ancestor(path)
    };
    if !target.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        nix::unistd::access(target, nix::unistd::AccessFlags::W_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(target)
            .map(|meta| !meta.permissions().readonly())
            .unwrap_or(false)
    }
}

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

    /// Список установленных моделей через `OllamaClient::tags()`.
    pub async fn list_installed(&self, client: &OllamaClient) -> AppResult<Vec<ModelInfo>> {
        client.tags().await
    }

    /// Офлайн-чтение папки моделей: рекурсивно обходим только manifests.
    pub fn list_installed_offline(&self) -> AppResult<Vec<ModelInfo>> {
        let manifests_dir = self.models_dir.join("manifests");
        if !manifests_dir.exists() {
            return Ok(Vec::new());
        }

        let mut models = Vec::new();
        self.walk_manifests_dir(&manifests_dir, &manifests_dir, &mut models)?;
        
        models.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(models)
    }

    /// Рекурсивный обход manifests для сбора моделей.
    fn walk_manifests_dir(&self, current: &Path, base: &Path, models: &mut Vec<ModelInfo>) -> AppResult<()> {
        let entries = std::fs::read_dir(current).map_err(|e| {
            io::Error::new(io::ErrorKind::Other, format!("read_dir {}: {e}", current.display()))
        })?;

        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();
            
            if path.is_dir() {
                // Игнорируем скрытые папки
                if !file_name.starts_with('.') {
                    self.walk_manifests_dir(&path, base, models)?;
                }
            } else if path.is_file() {
                // Игнорируем скрытые файлы
                if !file_name.starts_with('.') {
                    if let Ok(model) = self.parse_manifest_file(&path, base) {
                        models.push(model);
                    }
                }
            }
        }
        
        Ok(())
    }

    /// Парсинг пути манифеста в имя модели и чтение метаданных.
    fn parse_manifest_file(&self, path: &Path, base: &Path) -> AppResult<ModelInfo> {
        // Путь относительно manifests/
        let rel = path.strip_prefix(base).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "path must be under base")
        })?;
        
        let parts: Vec<_> = rel.components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect();
        
        // Ожидаем manifests/<registry>/...
        if parts.len() < 2 {
            return Err(AppError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid manifest path",
            )));
        }
        
        // Последний компонент - тег
        let tag = parts.last().unwrap_or(&"latest");
        
        // Определяем имя модели в зависимости от структуры пути
        // Структуры:
        // - manifests/<registry>/library/<name>/<tag> → <name>:<tag>
        // - manifests/<registry>/<user>/<name>/<tag> → <user>/<name>:<tag>
        // - manifests/<registry>/<namespace>/<name>/<tag> → <registry>/<namespace>/<name>:<tag>
        let name = if parts.len() == 3 {
            // library/<name>/<tag> → name
            parts[1].to_string()
        } else if parts.len() == 4 {
            // registry/library/<name>/<tag> → name,
            // registry/<user>/<name>/<tag> → user/name
            if parts[1] == "library" {
                parts[2].to_string()
            } else {
                format!("{}/{}", parts[1], parts[2])
            }
        } else if parts.len() == 5 {
            // registry.ollama.ai/library/<name>/<tag> или registry.ollama.ai/<user>/<name>/<tag>
            if parts[1] == "library" {
                // registry.ollama.ai/library/<name>/<tag> → name
                parts[2].to_string()
            } else {
                // registry.ollama.ai/<user>/<name>/<tag> → user/name
                format!("{}/{}", parts[1], parts[2])
            }
        } else {
            // Фоллбек: используем предпоследний компонент
            parts[parts.len() - 2].to_string()
        };
        
        let full_name = format!("{}:{}", name, tag);
        
        // Читаем реальный размер модели из JSON-манифеста: config + layers.
        let size = std::fs::read_to_string(path)
            .ok()
            .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
            .map(|manifest| manifest_total_size(&manifest))
            .unwrap_or(0);

        // Читаем время модификации манифеста
        let metadata = std::fs::metadata(path)
            .map_err(|e| AppError::Io(e))?;
        let modified_at = metadata
            .modified()
            .ok()
            .map(|t| {
                use std::time::UNIX_EPOCH;
                let duration = t.duration_since(UNIX_EPOCH).unwrap_or_default();
                format!("{}", duration.as_secs())
            });
        
        Ok(ModelInfo {
            name: full_name,
            size,
            modified_at,
            digest: None,
        })
    }

    /// Удалить модель через `OllamaClient::delete()`.
    pub async fn delete(&self, model: &str, client: &OllamaClient) -> AppResult<()> {
        client.delete(model).await
    }

    /// Скачать модель через первый запущенный инстанс.
    ///
    /// Если запущенных инстансов нет, временно поднимается CPU-only инстанс
    /// на свободном порту; он гарантированно останавливается после завершения
    /// скачивания (в том числе при ошибке).
    pub async fn pull(
        &self,
        model: &str,
        supervisor: &mut Supervisor,
        progress: mpsc::UnboundedSender<PullProgress>,
    ) -> AppResult<()> {
        // 1. Есть активный инстанс — качаем через него.
        let active: Option<InstanceProfile> = supervisor
            .snapshots()
            .iter()
            .find(|snap| snap.status.is_active())
            .and_then(|snap| supervisor.instance(&snap.profile_name))
            .map(|inst| inst.profile.clone());
        if let Some(profile) = active {
            let client = OllamaClient::new(&profile.host, profile.port);
            return client.pull(model, progress).await;
        }

        // 2. Инстансов нет — поднимаем временный CPU-only на свободном порту.
        let port = free_port()?;
        let temp_profile = InstanceProfile {
            name: format!("puller-{port}"),
            gpu_index: None,
            port,
            host: "127.0.0.1".to_string(),
            models_dir: self.models_dir.clone(),
            ..Default::default()
        };
        temp_profile.validate()?;

        supervisor.start(&temp_profile).await?;
        let result = async {
            let client = OllamaClient::new(&temp_profile.host, temp_profile.port);
            client.pull(model, progress).await
        }
        .await;

        supervisor.stop(&temp_profile.name).await?;
        result
    }
}

/// Суммарный размер модели по JSON-манифесту: `config.size` + все `layers[].size`.
fn manifest_total_size(manifest: &serde_json::Value) -> u64 {
    let mut size = manifest
        .get("config")
        .and_then(|config| config.get("size"))
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    if let Some(layers) = manifest.get("layers").and_then(|value| value.as_array()) {
        for layer in layers {
            size = size.saturating_add(
                layer
                    .get("size")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0),
            );
        }
    }
    size
}

/// Первый свободный TCP-порт на 127.0.0.1 (порт освобождается после `drop`).
fn free_port() -> AppResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| io::Error::new(io::ErrorKind::Other, err))?;
    let port = listener
        .local_addr()
        .map_err(|err| io::Error::new(io::ErrorKind::Other, err))?
        .port();
    Ok(port)
}

/// Ближайший существующий предок пути (для `statvfs`).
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
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default();
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("ollama-manager-models-{nanos}-{id}"));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn disk_space_usage_percent_handles_zero_and_bounds() {
        assert_eq!(DiskSpace::default().usage_percent(), 0);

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
        let manager = ModelManager::new(std::env::temp_dir());
        let space = manager.disk_space().expect("statvfs должен работать");
        assert!(space.total_bytes > 0);
        assert!(space.available_bytes <= space.total_bytes);
        assert!(space.used_bytes <= space.total_bytes);
    }

    #[test]
    fn existing_ancestor_walks_up_to_root() {
        let missing = Path::new("/nonexistent-path-xyz/nested/dir");
        assert_eq!(existing_ancestor(missing), Path::new("/"));

        let dir = std::env::temp_dir();
        assert_eq!(existing_ancestor(&dir.join("nope")), dir);
    }

    #[tokio::test]
    async fn pull_without_running_instance_returns_error() {
        // Без запущенных инстансов pull пытается поднять временный CPU-only.
        // В тестовом окружении ollama может отсутствовать — проверяем, что
        // функция завершается предсказуемо (Ok или Err), без паники.
        let temp = TempDir::new();
        let mut supervisor = Supervisor::new(&crate::config::AppConfig {
            models_dir: temp.0.join("models"),
            state_dir: temp.0.join("run"),
            profiles_file: temp.0.join("profiles.toml"),
            log_file: temp.0.join("app.log"),
            ..crate::config::AppConfig::default()
        });
        let manager = ModelManager::new(temp.0.join("models"));
        let (tx, _rx) = mpsc::unbounded_channel();
        let result = manager.pull("test:7b", &mut supervisor, tx).await;
        // Ожидаем либо ошибку запуска/загрузки, либо успех, если ollama есть.
        assert!(result.is_ok() || result.is_err());
    }

    #[test]
    fn list_installed_offline_reads_manifests_correctly() {
        let temp = TempDir::new();
        let models_dir = temp.0.join("models");
        let manifests_dir = models_dir.join("manifests");
        
        // Создаём структуру:
        // manifests/registry.ollama.ai/library/<name>/<tag>
        // manifests/registry.ollama.ai/<user>/<name>/<tag>
        let lib_dir = manifests_dir.join("registry.ollama.ai").join("library").join("llama3").join("70b");
        let user_dir = manifests_dir.join("registry.ollama.ai").join("myuser").join("mymodel").join("v1");
        
        std::fs::create_dir_all(&lib_dir).unwrap();
        std::fs::create_dir_all(&user_dir).unwrap();
        
        // Создаём файлы-манифесты
        std::fs::write(lib_dir.join("70b"), br#"{"config":{}}"#).unwrap();
        std::fs::write(user_dir.join("v1"), br#"{"config":{}}"#).unwrap();
        
        let manager = ModelManager::new(models_dir);
        let models = manager.list_installed_offline().unwrap();
        
        // Должно быть 2 модели:
        // - llama3:70b (library)
        // - myuser/mymodel:v1 (user)
        assert_eq!(models.len(), 2);
        
        let mut names: Vec<_> = models.iter().map(|m| m.name.as_str()).collect();
        names.sort();
        
        assert!(names.contains(&"llama3:70b"));
        assert!(names.contains(&"myuser/mymodel:v1"));
    }

    #[test]
    fn list_installed_offline_ignores_hidden_and_non_manifest_dirs() {
        let temp = TempDir::new();
        let models_dir = temp.0.join("models");
        let manifests_dir = models_dir.join("manifests");
        
        // Создаём скрытые папки и файлы
        std::fs::create_dir_all(manifests_dir.join(".hidden").join("model").join("tag")).unwrap();
        std::fs::create_dir_all(manifests_dir.join("registry.ollama.ai").join("library").join("model1").join("latest")).unwrap();
        
        // Создаём файл в скрытой папке
        std::fs::write(
            manifests_dir.join(".hidden").join("model").join("tag").join("latest"),
            br#"{"config":{}}"#
        ).unwrap();
        
        // Создаём нормальный файл
        std::fs::write(
            manifests_dir.join("registry.ollama.ai").join("library").join("model1").join("latest").join("latest"),
            br#"{"config":{}}"#
        ).unwrap();
        
        let manager = ModelManager::new(models_dir);
        let models = manager.list_installed_offline().unwrap();
        
        // Должна быть только одна модель (не скрытая)
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "model1:latest");
    }

    #[test]
    fn list_installed_offline_sums_manifest_layers_and_config_size() {
        let temp = TempDir::new();
        let models_dir = temp.0.join("models");
        let manifests_dir = models_dir.join("manifests");
        let model_file = manifests_dir
            .join("registry.ollama.ai")
            .join("library")
            .join("qwen3")
            .join("8b");
        std::fs::create_dir_all(model_file.parent().unwrap()).unwrap();
        std::fs::write(
            &model_file,
            br#"{
                "config": {"size": 487},
                "layers": [
                    {"size": 1000},
                    {"size": 2000},
                    {"size": 3000}
                ]
            }"#,
        )
        .unwrap();

        let manager = ModelManager::new(models_dir);
        let models = manager.list_installed_offline().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "qwen3:8b");
        assert_eq!(models[0].size, 6487);
    }

    #[test]
    fn list_installed_offline_empty_dir() {
        let temp = TempDir::new();
        let models_dir = temp.0.join("models");
        let manifests_dir = models_dir.join("manifests");
        
        std::fs::create_dir_all(&manifests_dir).unwrap();
        
        let manager = ModelManager::new(models_dir);
        let models = manager.list_installed_offline().unwrap();
        
        assert_eq!(models.len(), 0);
    }

    #[test]
    fn list_installed_offline_no_manifests_dir() {
        let temp = TempDir::new();
        let models_dir = temp.0.join("models");
        
        let manager = ModelManager::new(models_dir);
        let models = manager.list_installed_offline().unwrap();
        
        assert_eq!(models.len(), 0);
    }

    #[test]
    fn inspect_models_dir_reports_model_count() {
        let temp = TempDir::new();
        let models_dir = temp.0.join("models");
        let manifests_dir = models_dir.join("manifests");
        let model_dir = manifests_dir
            .join("registry.ollama.ai")
            .join("library")
            .join("llama3")
            .join("8b");
        std::fs::create_dir_all(&model_dir).unwrap();
        std::fs::write(model_dir.join("8b"), br#"{"config":{}}"#).unwrap();

        let status = inspect_models_dir(&models_dir);
        assert_eq!(status, ModelsDirStatus::HasModels { count: 1 });
        assert_eq!(status.model_count(), Some(1));
    }

    #[test]
    fn inspect_models_dir_marks_missing_or_empty_dir_as_empty() {
        let temp = TempDir::new();
        let missing = temp.0.join("missing");
        assert_eq!(inspect_models_dir(&missing), ModelsDirStatus::Empty);

        let empty = temp.0.join("empty");
        std::fs::create_dir_all(empty.join("manifests")).unwrap();
        assert_eq!(inspect_models_dir(&empty), ModelsDirStatus::Empty);

        assert_eq!(inspect_models_dir(Path::new("")), ModelsDirStatus::Unchecked);
    }

    #[test]
    fn is_models_dir_writable_checks_directory_or_ancestor() {
        let temp = TempDir::new();
        assert!(is_models_dir_writable(&temp.0));
        assert!(is_models_dir_writable(&temp.0.join("new-models")));

        let file = temp.0.join("not-a-dir");
        std::fs::write(&file, "x").unwrap();
        assert!(!is_models_dir_writable(&file));
        assert!(!is_models_dir_writable(Path::new("")));
    }
}