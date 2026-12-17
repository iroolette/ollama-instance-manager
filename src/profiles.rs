//! Профили инстансов Ollama: модель, валидация, хранение в TOML.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Тип KV-кэша Ollama (`OLLAMA_KV_CACHE_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KvCacheType {
    F16,
    Q8_0,
    Q4_0,
}

impl KvCacheType {
    /// Значение для переменной окружения `OLLAMA_KV_CACHE_TYPE`.
    pub fn as_env_value(self) -> &'static str {
        match self {
            Self::F16 => "f16",
            Self::Q8_0 => "q8_0",
            Self::Q4_0 => "q4_0",
        }
    }
}

/// Профиль одного инстанса `ollama serve`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstanceProfile {
    /// Уникальное имя профиля.
    pub name: String,
    /// Привязка к GPU через `CUDA_VISIBLE_DEVICES`; `None` — CPU-only.
    #[serde(default)]
    pub gpu_index: Option<u32>,
    /// TCP-порт инстанса.
    pub port: u16,
    /// Хост для `OLLAMA_HOST` (например, `127.0.0.1`).
    #[serde(default = "default_host")]
    pub host: String,
    /// Общая папка моделей (`OLLAMA_MODELS`).
    pub models_dir: PathBuf,
    /// `OLLAMA_KEEP_ALIVE`.
    #[serde(default)]
    pub keep_alive: Option<String>,
    /// `OLLAMA_NUM_PARALLEL`.
    #[serde(default)]
    pub num_parallel: Option<u32>,
    /// `OLLAMA_MAX_LOADED_MODELS`.
    #[serde(default)]
    pub max_loaded_models: Option<u32>,
    /// `OLLAMA_CONTEXT_LENGTH`.
    #[serde(default)]
    pub context_length: Option<u32>,
    /// `OLLAMA_FLASH_ATTENTION`.
    #[serde(default)]
    pub flash_attention: Option<bool>,
    /// `OLLAMA_KV_CACHE_TYPE`.
    #[serde(default)]
    pub kv_cache_type: Option<KvCacheType>,
    /// Дополнительные аргументы запуска `ollama serve`.
    #[serde(default)]
    pub extra_args: Vec<String>,
}

impl InstanceProfile {
    /// Создать профиль с минимальными значениями по умолчанию.
    pub fn new(name: impl Into<String>, port: u16, models_dir: PathBuf) -> Self {
        Self {
            name: name.into(),
            gpu_index: None,
            port,
            host: default_host(),
            models_dir,
            keep_alive: None,
            num_parallel: None,
            max_loaded_models: None,
            context_length: None,
            flash_attention: None,
            kv_cache_type: None,
            extra_args: Vec::new(),
        }
    }

    /// Значение `OLLAMA_HOST` в формате `host:port`.
    pub fn ollama_host(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// Базовый URL HTTP API инстанса.
    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    /// Собрать переменные окружения для дочернего процесса `ollama serve`.
    ///
    /// Возвращает вектор пар `(имя, значение)`; пустые/неустановленные
    /// опции не включаются.
    pub fn env_vars(&self) -> Vec<(String, String)> {
        let mut vars = Vec::new();
        if let Some(gpu) = self.gpu_index {
            vars.push(("CUDA_VISIBLE_DEVICES".to_string(), gpu.to_string()));
        }
        vars.push(("OLLAMA_HOST".to_string(), self.ollama_host()));
        vars.push((
            "OLLAMA_MODELS".to_string(),
            self.models_dir.display().to_string(),
        ));
        if let Some(v) = &self.keep_alive {
            vars.push(("OLLAMA_KEEP_ALIVE".to_string(), v.clone()));
        }
        if let Some(v) = self.num_parallel {
            vars.push(("OLLAMA_NUM_PARALLEL".to_string(), v.to_string()));
        }
        if let Some(v) = self.max_loaded_models {
            vars.push(("OLLAMA_MAX_LOADED_MODELS".to_string(), v.to_string()));
        }
        if let Some(v) = self.context_length {
            vars.push(("OLLAMA_CONTEXT_LENGTH".to_string(), v.to_string()));
        }
        if let Some(v) = self.flash_attention {
            vars.push(("OLLAMA_FLASH_ATTENTION".to_string(), v.to_string()));
        }
        if let Some(v) = self.kv_cache_type {
            vars.push((
                "OLLAMA_KV_CACHE_TYPE".to_string(),
                v.as_env_value().to_string(),
            ));
        }
        vars
    }

    /// Проверить корректность профиля.
    pub fn validate(&self) -> AppResult<()> {
        if self.name.trim().is_empty() {
            return Err(AppError::InvalidProfile(
                "имя профиля не может быть пустым".to_string(),
            ));
        }
        if self.port == 0 {
            return Err(AppError::InvalidProfile(
                "порт должен быть в диапазоне 1..=65535".to_string(),
            ));
        }
        if self.host.trim().is_empty() {
            return Err(AppError::InvalidProfile(
                "хост не может быть пустым".to_string(),
            ));
        }
        Ok(())
    }
}

/// Набор профилей, сериализуемый в TOML (`[profiles.<имя>]`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileStore {
    /// Профили по имени.
    #[serde(default)]
    pub profiles: BTreeMap<String, InstanceProfile>,
}

impl ProfileStore {
    /// Загрузить профили из TOML-файла; отсутствующий файл — пустой набор.
    pub fn load(path: &Path) -> AppResult<Self> {
        if !path.exists() {
            tracing::debug!(path = ?path, "profiles: файл не найден, создаётся пустой набор");
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(path)?;
        tracing::debug!(path = ?path, "profiles: загружено из файла");
        let store: Self = toml::from_str(&content)?;
        Ok(store)
    }

    /// Сохранить профили в TOML-файл.
    pub fn save(&self, path: &Path) -> AppResult<()> {
        let content = toml::to_string(&self)?;
        std::fs::write(path, content)?;
        tracing::debug!(path = ?path, "profiles: сохранено в файл");
        Ok(())
    }

    /// Получить профиль по имени.
    pub fn get(&self, name: &str) -> Option<&InstanceProfile> {
        self.profiles.get(name)
    }

    /// Добавить или обновить профиль, проверив уникальность имени и порта.
    pub fn upsert(&mut self, profile: InstanceProfile) -> AppResult<()> {
        let name = profile.name.clone();

        // Уникальность имени: проверяем, нет ли уже другого профиля с тем же именем,
        // который отличается от обновляемого.
        if let Some(existing) = self.profiles.get(&name) {
            if existing.gpu_index != profile.gpu_index
                || existing.port != profile.port
                || existing.models_dir != profile.models_dir
            {
                return Err(AppError::InvalidProfile(format!(
                    "профиль с именем \"{}\" уже существует и отличается",
                    name
                )));
            }
        }

        // Уникальность порта: ни один другой профиль не должен использовать этот порт.
        let port = profile.port;
        for (other_name, other) in self.profiles.iter() {
            if other_name != &name && other.port == port {
                return Err(AppError::InvalidProfile(format!(
                    "порт {} уже занят профилем \"{}\"",
                    port, other_name
                )));
            }
        }

        self.profiles.insert(name, profile);
        Ok(())
    }

    /// Удалить профиль по имени.
    pub fn remove(&mut self, name: &str) {
        self.profiles.remove(name);
    }

    /// Создать дефолтный профиль "primary", если файл пуст.
    pub fn ensure_default(&mut self, models_dir: PathBuf) -> AppResult<()> {
        if self.profiles.is_empty() {
            let default_profile = InstanceProfile {
                name: "primary".to_string(),
                gpu_index: Some(0),
                port: 11434,
                host: default_host(),
                models_dir,
                ..Default::default()
            };
            self.upsert(default_profile)?;
        }
        Ok(())
    }
}

impl Default for InstanceProfile {
    fn default() -> Self {
        Self {
            name: String::default(),
            gpu_index: None,
            port: 11434,
            host: default_host(),
            models_dir: PathBuf::from("/models"),
            keep_alive: None,
            num_parallel: None,
            max_loaded_models: None,
            context_length: None,
            flash_attention: None,
            kv_cache_type: None,
            extra_args: Vec::new(),
        }
    }
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Уникальный временный TOML-файл, удаляемый при выходе из теста.
    struct TempPath(PathBuf);

    impl TempPath {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default();
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("ollama_profiles_{nanos}_{id}.toml"));
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn load_missing_file_returns_empty() {
        let temp = TempPath::new();
        let store = ProfileStore::load(temp.path()).unwrap();
        assert!(store.profiles.is_empty());
    }

    #[test]
    fn load_empty_file_returns_empty() {
        let temp = TempPath::new();
        fs::write(temp.path(), "").unwrap();
        let store = ProfileStore::load(temp.path()).unwrap();
        assert!(store.profiles.is_empty());
    }

    #[test]
    fn load_broken_toml_returns_error() {
        let temp = TempPath::new();
        fs::write(temp.path(), "[profiles.primary\nname = \"primary\"\n").unwrap();
        let result = ProfileStore::load(temp.path());
        assert!(matches!(result, Err(AppError::TomlDeserialize(_))));
    }

    #[test]
    fn load_valid_toml() {
        let temp = TempPath::new();
        let content = r#"
[profiles.primary]
name = "primary"
port = 11434
host = "127.0.0.1"
models_dir = "/models"
gpu_index = 0
"#;
        fs::write(temp.path(), content).unwrap();
        let store = ProfileStore::load(temp.path()).unwrap();
        assert_eq!(store.profiles.len(), 1);
        let profile = store.profiles.get("primary").unwrap();
        assert_eq!(profile.name, "primary");
        assert_eq!(profile.port, 11434);
        assert_eq!(profile.gpu_index, Some(0));
    }

    #[test]
    fn save_load_roundtrip() {
        let temp = TempPath::new();
        let mut store = ProfileStore::default();
        let profile = InstanceProfile {
            name: "test".to_string(),
            port: 11435,
            gpu_index: Some(1),
            models_dir: PathBuf::from("/test-models"),
            ..Default::default()
        };
        store.upsert(profile).unwrap();

        store.save(temp.path()).unwrap();
        let loaded = ProfileStore::load(temp.path()).unwrap();
        assert_eq!(loaded.profiles.len(), 1);
        let loaded_profile = loaded.profiles.get("test").unwrap();
        assert_eq!(loaded_profile.name, "test");
        assert_eq!(loaded_profile.port, 11435);
        assert_eq!(loaded_profile.gpu_index, Some(1));
    }

    #[test]
    fn validate_empty_name() {
        let mut profile = InstanceProfile::default();
        profile.name = "".to_string();
        let result = profile.validate();
        assert!(result.is_err());
    }

    #[test]
    fn validate_port_zero() {
        let mut profile = InstanceProfile::default();
        profile.name = "test".to_string();
        profile.port = 0;
        let result = profile.validate();
        assert!(result.is_err());
    }

    #[test]
    fn validate_empty_host() {
        let mut profile = InstanceProfile::default();
        profile.name = "test".to_string();
        profile.host = "".to_string();
        let result = profile.validate();
        assert!(result.is_err());
    }

    #[test]
    fn validate_valid_profile() {
        let profile = InstanceProfile::new("valid", 11434, PathBuf::from("/models"));
        let result = profile.validate();
        assert!(result.is_ok());
    }

    #[test]
    fn upsert_duplicate_name() {
        let mut store = ProfileStore::default();
        let p1 = InstanceProfile::new("dup", 11434, PathBuf::from("/models"));
        store.upsert(p1).unwrap();

        let p2 = InstanceProfile::new("dup", 11435, PathBuf::from("/models2"));
        let result = store.upsert(p2);
        assert!(result.is_err());
    }

    #[test]
    fn upsert_duplicate_port() {
        let mut store = ProfileStore::default();
        let p1 = InstanceProfile::new("p1", 11434, PathBuf::from("/models"));
        store.upsert(p1).unwrap();

        let p2 = InstanceProfile::new("p2", 11434, PathBuf::from("/models"));
        let result = store.upsert(p2);
        assert!(result.is_err());
    }

    #[test]
    fn upsert_same_profile_allowed() {
        let mut store = ProfileStore::default();
        let p1 = InstanceProfile::new("same", 11434, PathBuf::from("/models"));
        store.upsert(p1).unwrap();

        let p2 = InstanceProfile::new("same", 11434, PathBuf::from("/models"));
        let result = store.upsert(p2);
        assert!(result.is_ok());
    }

    #[test]
    fn ensure_default_creates_profile() {
        let mut store = ProfileStore::default();
        store
            .ensure_default(PathBuf::from("/default-models"))
            .unwrap();
        assert_eq!(store.profiles.len(), 1);
        let profile = store.profiles.get("primary").unwrap();
        assert_eq!(profile.name, "primary");
        assert_eq!(profile.port, 11434);
        assert_eq!(profile.gpu_index, Some(0));
    }

    #[test]
    fn ensure_default_noop_if_profiles_exist() {
        let mut store = ProfileStore::default();
        let p = InstanceProfile::new("existing", 11434, PathBuf::from("/models"));
        store.upsert(p).unwrap();

        store
            .ensure_default(PathBuf::from("/default-models"))
            .unwrap();
        assert_eq!(store.profiles.len(), 1);
        assert!(store.profiles.get("existing").is_some());
    }
}
