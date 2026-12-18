//! Пути, TOML-конфигурация и настройки приложения.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::i18n::Language;

/// Настройки приложения `ollama-instance-manager`.
///
/// Загружаются из `~/.config/ollama-instance-manager/config.toml` (Linux).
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
    /// Язык интерфейса (EN/RU).
    pub language: Language,
}

impl Default for AppConfig {
    fn default() -> Self {
        let dirs = default_project_dirs();
        let config_dir = dirs
            .as_ref()
            .map(|d| d.config_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".ollama-instance-manager/config"));
        let data_dir = dirs
            .as_ref()
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".ollama-instance-manager/data"));

        let models_dir = resolve_models_dir(
            std::env::var_os("OLLAMA_MODELS").as_deref(),
            home_dir().as_deref(),
            data_dir.join("models"),
        );

        Self {
            models_dir,
            state_dir: data_dir.join("run"),
            profiles_file: config_dir.join("profiles.toml"),
            log_file: config_dir.join("ollama-instance-manager.log"),
            refresh_interval_ms: 1000,
            ollama_binary: "ollama".to_string(),
            default_host: "127.0.0.1".to_string(),
            language: Language::default(),
        }
    }
}

impl AppConfig {
    /// Путь к основному файлу конфигурации.
    pub fn config_file_path() -> PathBuf {
        default_project_dirs()
            .map(|d| d.config_dir().join("config.toml"))
            .unwrap_or_else(|| PathBuf::from(".ollama-instance-manager/config/config.toml"))
    }

    /// Загрузить конфигурацию; при отсутствии файла вернуть `Default` с автоопределением языка.
    ///
    /// Папка моделей по умолчанию берётся из `OLLAMA_MODELS`, иначе
    /// `~/.ollama/models` (без сканирования системных каталогов).
    pub fn load() -> AppResult<Self> {
        let path = Self::config_file_path();
        if !path.exists() {
            let mut config = Self::default();
            config.language = crate::i18n::detect_from_lang();
            return Ok(config);
        }
        let contents = std::fs::read_to_string(&path)?;
        let config: Self = toml::from_str(&contents)?;
        Ok(config)
    }

    /// Сохранить конфигурацию в TOML.
    pub fn save(&self) -> AppResult<()> {
        self.save_to(&Self::config_file_path())
    }

    /// Сохранить конфигурацию в указанный файл (используется также в тестах).
    pub fn save_to(&self, path: &Path) -> AppResult<()> {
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
    ProjectDirs::from("dev", "ollama-instance-manager", "ollama-instance-manager")
}

/// Домашний каталог пользователя через `directories`.
fn home_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf())
}

/// Предсказуемо выбрать папку моделей по умолчанию.
///
/// Приоритет: непустая переменная `OLLAMA_MODELS`, затем `~/.ollama/models`,
/// затем переданный fallback (если домашний каталог недоступен).
fn resolve_models_dir(
    env_value: Option<&OsStr>,
    home: Option<&Path>,
    fallback: PathBuf,
) -> PathBuf {
    if let Some(raw) = env_value {
        let value = raw.to_string_lossy();
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    match home {
        Some(home) => home.join(".ollama").join("models"),
        None => fallback,
    }
}

/// Временный каталог для тестов, удаляемый при выходе из теста.
#[cfg(test)]
pub(crate) mod test_support {
    use super::AppConfig;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Уникальный временный каталог с изолированными путями конфигурации и профилей.
    pub(crate) struct TempDir(PathBuf);

    impl TempDir {
        pub(crate) fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default();
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("ollama-manager-test-{nanos}-{id}"));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }

        pub(crate) fn config_file_path(&self) -> PathBuf {
            self.0.join("config.toml")
        }

        pub(crate) fn config(&self) -> AppConfig {
            AppConfig {
                models_dir: self.0.join("models"),
                state_dir: self.0.join("run"),
                profiles_file: self.0.join("profiles.toml"),
                log_file: self.0.join("app.log"),
                ..AppConfig::default()
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::test_support::TempDir;
    use std::fs;

    #[test]
    fn default_config_uses_env_or_home_for_models_dir() {
        let config = AppConfig::default();
        if let Some(raw) = std::env::var_os("OLLAMA_MODELS") {
            let value = raw.to_string_lossy();
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                assert_eq!(config.models_dir, PathBuf::from(trimmed));
                return;
            }
        }
        if let Some(home) = home_dir() {
            assert_eq!(config.models_dir, home.join(".ollama").join("models"));
        } else {
            assert!(config.models_dir.ends_with("models"));
        }
    }

    #[test]
    fn resolve_models_dir_prefers_env_value() {
        let resolved = resolve_models_dir(
            Some(OsStr::new("/custom/models")),
            Some(Path::new("/home/tester")),
            PathBuf::from("/fallback/models"),
        );
        assert_eq!(resolved, PathBuf::from("/custom/models"));
    }

    #[test]
    fn resolve_models_dir_falls_back_to_home_ollama() {
        let resolved = resolve_models_dir(
            None,
            Some(Path::new("/home/tester")),
            PathBuf::from("/fallback/models"),
        );
        assert_eq!(
            resolved,
            PathBuf::from("/home/tester/.ollama/models")
        );
    }

    #[test]
    fn resolve_models_dir_ignores_empty_env_and_uses_fallback_without_home() {
        let resolved = resolve_models_dir(
            Some(OsStr::new("   ")),
            None,
            PathBuf::from("/fallback/models"),
        );
        assert_eq!(resolved, PathBuf::from("/fallback/models"));
    }

    #[test]
    fn save_and_load_roundtrip() {
        let temp = TempDir::new();
        let config = AppConfig {
            models_dir: temp.path().join("models"),
            state_dir: temp.path().join("run"),
            profiles_file: temp.path().join("profiles.toml"),
            log_file: temp.path().join("app.log"),
            refresh_interval_ms: 500,
            ollama_binary: "ollama-test".to_string(),
            default_host: "0.0.0.0".to_string(),
            language: Language::Ru,
        };

        // Сохраняем только во временный каталог.
        let config_path = temp.config_file_path();
        config.save_to(&config_path).unwrap();

        // Загружаем (но AppConfig::load() использует свой путь, поэтому проверим roundtrip через toml)
        let loaded: AppConfig = toml::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
        assert_eq!(loaded.refresh_interval_ms, 500);
        assert_eq!(loaded.ollama_binary, "ollama-test");
        assert_eq!(loaded.default_host, "0.0.0.0");
        assert_eq!(loaded.language, Language::Ru);
    }

}
