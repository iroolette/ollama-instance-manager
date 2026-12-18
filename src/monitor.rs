//! Периодический фоновый опрос GPU, системных метрик и инстансов.
//!
//! Здесь же находятся чистые функции диагностики окружения: разбор
//! `/proc/meminfo`, поиск `ollama` в `PATH` и разбор `ollama --version`,
//! проверка доступности TCP-портов.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::app::AppMessage;
use crate::config::AppConfig;
use crate::error::AppError;
use crate::gpu;
use crate::models::{DiskSpace, ModelManager};
use crate::profiles::ProfileStore;

/// Стандартный порт Ollama для диагностики на вкладке «Система».
pub const DEFAULT_OLLAMA_PORT: u16 = 11434;

/// Как часто (в тиках мониторинга) перепроверять `ollama --version`.
const OLLAMA_REFRESH_TICKS: u32 = 10;

/// Информация об оперативной памяти из `/proc/meminfo` (в килобайтах).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RamInfo {
    /// Всего RAM, КиБ (`MemTotal`).
    pub total_kb: u64,
    /// Доступно RAM, КиБ (`MemAvailable`, иначе `MemFree`).
    pub available_kb: u64,
}

impl RamInfo {
    /// Занятая RAM, КиБ.
    pub fn used_kb(&self) -> u64 {
        self.total_kb.saturating_sub(self.available_kb)
    }

    /// Всего RAM, МиБ.
    pub fn total_mb(&self) -> u64 {
        self.total_kb / 1024
    }

    /// Доступно RAM, МиБ.
    pub fn available_mb(&self) -> u64 {
        self.available_kb / 1024
    }

    /// Занято RAM, МиБ.
    pub fn used_mb(&self) -> u64 {
        self.used_kb() / 1024
    }

    /// Процент занятой RAM (0..=100).
    pub fn usage_percent(&self) -> u16 {
        if self.total_kb == 0 {
            return 0;
        }
        let percent = (self.used_kb() as u128 * 100) / self.total_kb as u128;
        percent.min(100) as u16
    }
}

/// Состояние TCP-порта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortState {
    /// Порт свободен (bind прошёл успешно).
    Available,
    /// Порт занят (владелец не определён).
    Busy,
    /// Порт занят управляемым инстансом.
    BusyByInstance,
    /// Не удалось выполнить проверку (например, некорректный хост).
    Error(String),
}

/// Результат проверки одного порта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortStatus {
    /// Хост, на котором проверялся порт.
    pub host: String,
    /// Номер порта.
    pub port: u16,
    /// Имена профилей, использующих этот порт (пусто для порта по умолчанию).
    pub profiles: Vec<String>,
    /// Состояние порта.
    pub state: PortState,
}

/// Информация о бинарнике `ollama` и его версии.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OllamaStatus {
    /// Найденный путь к исполняемому файлу.
    pub binary_path: Option<PathBuf>,
    /// Версия из `ollama --version`.
    pub version: Option<String>,
    /// Ошибка запуска/разбора версии (если путь найден).
    pub error: Option<String>,
}

/// Снимок диагностики окружения для вкладки «Система» и монитора.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemInfo {
    /// Общая и свободная RAM.
    pub ram: Option<RamInfo>,
    /// Ошибка чтения `/proc/meminfo`.
    pub ram_error: Option<String>,
    /// Путь, версия и ошибка проверки Ollama.
    pub ollama: OllamaStatus,
    /// Состояние проверенных портов.
    pub ports: Vec<PortStatus>,
    /// Место на диске под папкой моделей.
    pub disk: Option<DiskSpace>,
    /// Ошибка определения места на диске.
    pub disk_error: Option<String>,
}

/// Разобрать содержимое `/proc/meminfo`.
///
/// Использует `MemTotal` и `MemAvailable`; если `MemAvailable` отсутствует
/// (старые ядра), берётся `MemFree`. Некорректные строки пропускаются.
pub fn parse_meminfo(contents: &str) -> Option<RamInfo> {
    let mut total: Option<u64> = None;
    let mut available: Option<u64> = None;
    let mut free: Option<u64> = None;

    for line in contents.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(raw_value) = rest.split_whitespace().next() else {
            continue;
        };
        let Ok(value) = raw_value.parse::<u64>() else {
            continue;
        };
        match key.trim() {
            "MemTotal" => total = Some(value),
            "MemAvailable" => available = Some(value),
            "MemFree" => free = Some(value),
            _ => {}
        }
    }

    let total = total?;
    let available = available.or(free)?.min(total);
    Some(RamInfo {
        total_kb: total,
        available_kb: available,
    })
}

/// Прочитать RAM из `/proc/meminfo`.
pub fn read_ram_info() -> Result<RamInfo, String> {
    let contents = fs::read_to_string("/proc/meminfo")
        .map_err(|err| format!("не удалось прочитать /proc/meminfo: {err}"))?;
    parse_meminfo(&contents)
        .ok_or_else(|| "в /proc/meminfo не найдены поля MemTotal/MemAvailable".to_string())
}

/// Проверить, является ли путь исполняемым файлом.
#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

/// Проверить, является ли путь исполняемым файлом (не-Unix fallback).
#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

/// Найти бинарник в переданном значении `PATH`.
///
/// Если `binary` содержит разделитель пути, проверяется он сам.
pub fn find_binary_in_path(binary: &str, path_var: &OsStr) -> Option<PathBuf> {
    if binary.is_empty() {
        return None;
    }
    if binary.contains(std::path::MAIN_SEPARATOR) {
        let candidate = PathBuf::from(binary);
        return is_executable_file(&candidate).then_some(candidate);
    }
    std::env::split_paths(path_var)
        .map(|dir| dir.join(binary))
        .find(|candidate| is_executable_file(candidate))
}

/// Найти бинарник `ollama` (или указанное имя) в текущем `PATH`.
pub fn find_ollama_binary(binary_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    find_binary_in_path(binary_name, &path_var)
}

/// Извлечь версию из вывода `ollama --version`.
///
/// Поддерживает форматы вида `ollama version is 0.6.2` и
/// `ollama version is 0.9.0-rc1`, а также префикс `v`.
pub fn parse_ollama_version(output: &str) -> Option<String> {
    for token in output.split_whitespace() {
        let trimmed = token.trim_matches(|c: char| {
            !(c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+')
        });
        let candidate = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let starts_with_digit = candidate
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false);
        if starts_with_digit && candidate.contains('.') {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Запустить `<ollama> --version` с таймаутом и вернуть распознанную версию.
async fn run_ollama_version(path: &Path) -> Result<String, String> {
    let mut command = Command::new(path);
    command.arg("--version").kill_on_drop(true);

    let output = tokio::time::timeout(Duration::from_secs(2), command.output())
        .await
        .map_err(|_| "ollama --version не ответила за 2 секунды".to_string())?
        .map_err(|err| format!("не удалось запустить {}: {err}", path.display()))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if let Some(version) = parse_ollama_version(&combined) {
        return Ok(version);
    }
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".to_string());
        return Err(format!("ollama --version завершилась с кодом {code}"));
    }
    Err("не удалось распознать версию в выводе ollama --version".to_string())
}

/// Найти `ollama` и определить его версию.
pub async fn detect_ollama_status(binary_name: &str) -> OllamaStatus {
    let Some(path) = find_ollama_binary(binary_name) else {
        return OllamaStatus::default();
    };
    match run_ollama_version(&path).await {
        Ok(version) => OllamaStatus {
            binary_path: Some(path),
            version: Some(version),
            error: None,
        },
        Err(error) => OllamaStatus {
            binary_path: Some(path),
            version: None,
            error: Some(error),
        },
    }
}

/// Проверить доступность одного порта на хосте.
pub fn check_port(host: &str, port: u16) -> PortStatus {
    let state = match TcpListener::bind((host, port)) {
        Ok(listener) => {
            drop(listener);
            PortState::Available
        }
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => PortState::Busy,
        Err(err) => PortState::Error(err.to_string()),
    };
    PortStatus {
        host: host.to_string(),
        port,
        profiles: Vec::new(),
        state,
    }
}

/// Проверить список портов на хосте.
pub fn check_ports(host: &str, ports: &[u16]) -> Vec<PortStatus> {
    ports.iter().map(|port| check_port(host, *port)).collect()
}

/// Собрать все уникальные порты из профилей (или 11434, если профилей нет).
pub fn collect_ports(config: &AppConfig, profiles: &ProfileStore) -> Vec<PortStatus> {
    let mut grouped: BTreeMap<u16, (String, Vec<String>)> = BTreeMap::new();
    for profile in profiles.profiles.values() {
        let host = if profile.host.trim().is_empty() {
            config.default_host.clone()
        } else {
            profile.host.clone()
        };
        let entry = grouped
            .entry(profile.port)
            .or_insert_with(|| (host, Vec::new()));
        entry.1.push(profile.name.clone());
    }
    if grouped.is_empty() {
        grouped.insert(
            DEFAULT_OLLAMA_PORT,
            (config.default_host.clone(), Vec::new()),
        );
    }
    grouped
        .into_iter()
        .map(|(port, (host, names))| {
            let mut status = check_port(&host, port);
            status.profiles = names;
            status
        })
        .collect()
}

/// Собрать системные метрики (RAM, порты, диск) с уже определённым статусом Ollama.
pub fn collect_system_info(config: &AppConfig, ollama: OllamaStatus) -> SystemInfo {
    let profiles = ProfileStore::load(&config.profiles_file).unwrap_or_default();
    let mut info = SystemInfo {
        ollama,
        ports: collect_ports(config, &profiles),
        ..SystemInfo::default()
    };

    match read_ram_info() {
        Ok(ram) => info.ram = Some(ram),
        Err(err) => info.ram_error = Some(err),
    }

    let models = ModelManager::new(config.models_dir.clone());
    match models.disk_space() {
        Ok(disk) => info.disk = Some(disk),
        Err(err) => info.disk_error = Some(err.to_string()),
    }

    info
}

/// Запустить фоновую задачу мониторинга.
///
/// Каждый интервал:
/// - опрашивает GPU через `gpu::detect_gpus` в `spawn_blocking`;
/// - собирает RAM, доступность порта Ollama и место на диске;
/// - раз в `OLLAMA_REFRESH_TICKS` тиков обновляет путь/версию `ollama`.
///
/// Результаты отправляются в канал `tx` сообщениями `AppMessage`.
pub fn spawn(
    tx: mpsc::UnboundedSender<AppMessage>,
    config: AppConfig,
    interval: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval.max(Duration::from_millis(100)));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut ollama_status = OllamaStatus::default();
        let mut ticks_until_ollama_refresh: u32 = 0;

        loop {
            ticker.tick().await;

            let result = tokio::task::spawn_blocking(gpu::detect_gpus).await;
            let gpu_msg = match result {
                Ok(Ok(gpus)) => AppMessage::GpuUpdated(gpus),
                Ok(Err(AppError::Gpu(message))) => AppMessage::GpuError(message),
                Ok(Err(err)) => AppMessage::Error(err.to_string()),
                Err(err) => AppMessage::Error(format!("задача мониторинга: {err}")),
            };
            if tx.send(gpu_msg).is_err() {
                break;
            }

            if ticks_until_ollama_refresh == 0 {
                ollama_status = detect_ollama_status(&config.ollama_binary).await;
                ticks_until_ollama_refresh = OLLAMA_REFRESH_TICKS;
            } else {
                ticks_until_ollama_refresh -= 1;
            }

            let system_info = collect_system_info(&config, ollama_status.clone());
            if tx.send(AppMessage::SystemUpdated(system_info)).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "ollama-manager-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("создать временный каталог");
        dir
    }

    #[test]
    fn parse_meminfo_reads_total_and_available() {
        let sample = "\
MemTotal:       32768000 kB
MemFree:         2048000 kB
MemAvailable:   16384000 kB
Buffers:          123456 kB
Cached:          8000000 kB
";
        let ram = parse_meminfo(sample).expect("meminfo должен разобраться");
        assert_eq!(ram.total_kb, 32_768_000);
        assert_eq!(ram.available_kb, 16_384_000);
        assert_eq!(ram.used_kb(), 16_384_000);
        assert_eq!(ram.total_mb(), 32_000);
        assert_eq!(ram.available_mb(), 16_000);
        assert_eq!(ram.used_mb(), 16_000);
        assert_eq!(ram.usage_percent(), 50);
    }

    #[test]
    fn parse_meminfo_falls_back_to_memfree_and_skips_bad_lines() {
        let sample = "\
мусор без двоеточия
MemTotal: not-a-number kB
MemTotal: 1000 kB
MemFree: 250 kB
MemAvailable: broken
";
        let ram = parse_meminfo(sample).expect("должен использоваться MemFree");
        assert_eq!(ram.total_kb, 1000);
        assert_eq!(ram.available_kb, 250);
    }

    #[test]
    fn parse_meminfo_clamps_available_and_requires_total() {
        let clamped = parse_meminfo("MemTotal: 100 kB\nMemAvailable: 999 kB\n").unwrap();
        assert_eq!(clamped.available_kb, 100);
        assert_eq!(clamped.usage_percent(), 0);

        assert!(parse_meminfo("MemAvailable: 100 kB\n").is_none());
        assert!(parse_meminfo("MemTotal: 100 kB\n").is_none());
    }

    #[test]
    fn parse_ollama_version_variants() {
        assert_eq!(
            parse_ollama_version("ollama version is 0.6.2\n").as_deref(),
            Some("0.6.2")
        );
        assert_eq!(
            parse_ollama_version("WARNING: something\nollama version is 0.9.0-rc1").as_deref(),
            Some("0.9.0-rc1")
        );
        assert_eq!(parse_ollama_version("v1.2.3\n").as_deref(), Some("1.2.3"));
        assert_eq!(parse_ollama_version("command failed without version"), None);
        assert_eq!(parse_ollama_version(""), None);
    }

    #[test]
    fn parse_meminfo_error_handling_and_defaults() {
        let ram = RamInfo::default();
        assert_eq!(ram.usage_percent(), 0);
        assert_eq!(ram.used_mb(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn find_binary_in_path_prefers_executable() {
        use std::os::unix::fs::PermissionsExt;

        let dir1 = unique_temp_dir("path1");
        let dir2 = unique_temp_dir("path2");
        let non_exec = dir1.join("ollama");
        fs::write(&non_exec, "not executable").unwrap();
        fs::set_permissions(&non_exec, fs::Permissions::from_mode(0o644)).unwrap();

        let exec = dir2.join("ollama");
        fs::write(&exec, "#!/bin/sh\necho test\n").unwrap();
        fs::set_permissions(&exec, fs::Permissions::from_mode(0o755)).unwrap();

        let path_var = OsString::from(format!("{}:{}", dir1.display(), dir2.display()));
        assert_eq!(find_binary_in_path("ollama", &path_var), Some(exec));

        let only_bad = OsString::from(dir1.display().to_string());
        assert_eq!(find_binary_in_path("ollama", &only_bad), None);
        assert_eq!(find_binary_in_path("", &path_var), None);

        let _ = fs::remove_dir_all(dir1);
        let _ = fs::remove_dir_all(dir2);
    }

    #[test]
    fn check_port_detects_busy_and_available_ports() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("занять эфемерный порт");
        let busy_port = listener.local_addr().unwrap().port();
        assert_eq!(check_port("127.0.0.1", busy_port).state, PortState::Busy);
        drop(listener);

        let probe = TcpListener::bind("127.0.0.1:0").expect("получить свободный порт");
        let free_port = probe.local_addr().unwrap().port();
        drop(probe);
        assert_eq!(
            check_port("127.0.0.1", free_port).state,
            PortState::Available
        );
    }

    #[test]
    fn check_ports_preserves_order() {
        let ports = check_ports("127.0.0.1", &[0, 0]);
        assert_eq!(ports.len(), 2);
        assert_eq!(ports[0].port, 0);
        assert_eq!(ports[1].port, 0);
        assert_eq!(ports[0].host, "127.0.0.1");
        assert!(ports[0].profiles.is_empty());
    }

    #[test]
    fn collect_ports_uses_profiles_and_default_fallback() {
        let config = AppConfig::default();
        let empty = ProfileStore::default();
        let fallback = collect_ports(&config, &empty);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].port, DEFAULT_OLLAMA_PORT);
        assert!(fallback[0].profiles.is_empty());

        let mut store = ProfileStore::default();
        let mut a = crate::profiles::InstanceProfile::new("alpha", 11434, PathBuf::from("/models"));
        a.host = "127.0.0.1".to_string();
        let mut b = crate::profiles::InstanceProfile::new("beta", 11435, PathBuf::from("/models"));
        b.host = "127.0.0.1".to_string();
        store.profiles.insert(a.name.clone(), a);
        store.profiles.insert(b.name.clone(), b);
        let ports = collect_ports(&config, &store);
        assert_eq!(ports.len(), 2);
        assert_eq!(ports[0].port, 11434);
        assert_eq!(ports[0].profiles, vec!["alpha".to_string()]);
        assert_eq!(ports[1].port, 11435);
        assert_eq!(ports[1].profiles, vec!["beta".to_string()]);
    }

    #[tokio::test]
    async fn detect_ollama_reports_missing_binary() {
        let status = detect_ollama_status("ollama-manager-missing-binary-xyz").await;
        assert!(status.binary_path.is_none());
        assert!(status.version.is_none());
        assert!(status.error.is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn detect_ollama_reads_version_from_fake_executable() {
        use std::os::unix::fs::PermissionsExt;

        let dir = unique_temp_dir("ollama-bin");
        let fake = dir.join("ollama");
        fs::write(&fake, "#!/bin/sh\necho 'ollama version is 0.5.7'\n").unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();

        let status = detect_ollama_status(fake.to_str().unwrap()).await;
        assert_eq!(status.binary_path.as_deref(), Some(fake.as_path()));
        assert_eq!(status.version.as_deref(), Some("0.5.7"));
        assert!(status.error.is_none());

        let _ = fs::remove_dir_all(dir);
    }
}
