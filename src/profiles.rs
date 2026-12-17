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
    /// опции не включаются. Реализация — на этапе `profiles`.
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
    ///
    /// Заглушка каркаса: файл не читается, возвращается пустой набор.
    pub fn load(_path: &Path) -> AppResult<Self> {
        tracing::debug!("profiles::ProfileStore::load: заглушка каркаса");
        Ok(Self::default())
    }

    /// Сохранить профили в TOML-файл.
    ///
    /// Заглушка каркаса: запись появится вместе с редактором профилей.
    pub fn save(&self, _path: &Path) -> AppResult<()> {
        Err(AppError::NotImplemented("сохранение профилей"))
    }

    /// Получить профиль по имени.
    pub fn get(&self, name: &str) -> Option<&InstanceProfile> {
        self.profiles.get(name)
    }
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}
