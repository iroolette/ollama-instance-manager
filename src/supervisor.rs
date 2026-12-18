//! Жизненный цикл дочерних процессов `ollama serve`: PID, логи, SIGTERM/SIGKILL.
//!
//! Супервизор запускает `ollama serve` с переменными окружения профиля,
//! проверяет занятость порта и бинарник, ждёт готовности через
//! [`OllamaClient::version`], ведёт PID-файлы и лог-файлы в `state_dir`,
//! останавливает процессы сигналами `nix` и чистит сирот при старте.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::app::AppMessage;
use crate::config::AppConfig;
use crate::error::{AppError, AppResult};
use crate::monitor::find_ollama_binary;
use crate::ollama::{LoadedModel, OllamaClient};
use crate::profiles::InstanceProfile;

/// Таймаут ожидания готовности `/api/version` после spawn.
const READY_TIMEOUT: Duration = Duration::from_secs(30);
/// Таймаут ожидания завершения процесса после `SIGTERM`.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// Таймаут ожидания после `SIGKILL`.
const KILL_WAIT: Duration = Duration::from_secs(2);
/// Интервал опроса готовности/завершения.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Таймаут HTTP-запроса `/api/ps` при обновлении снимков.
const PS_TIMEOUT: Duration = Duration::from_secs(1);
/// Максимальный объём хвоста лог-файла, читаемый для UI.
const LOG_TAIL_BYTES: u64 = 256 * 1024;

/// Статус управляемого инстанса.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerStatus {
    /// Процесс не запущен.
    Stopped,
    /// Процесс запущен, ожидается готовность `/api/version`.
    Starting,
    /// Инстанс готов и отвечает на запросы.
    Running,
    /// Отправлен сигнал остановки, процесс завершается.
    Stopping,
    /// Ошибка запуска/остановки/работы.
    Error(String),
}

impl ServerStatus {
    /// Человекочитаемая метка статуса для UI.
    pub fn label(&self) -> &str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Error(_) => "error",
        }
    }

    /// Является ли инстанс активным (запускается/работает/останавливается).
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping)
    }
}

/// Снимок состояния инстанса для отображения и сообщений монитора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceSnapshot {
    /// Имя профиля.
    pub profile_name: String,
    /// Текущий статус.
    pub status: ServerStatus,
    /// PID дочернего процесса, если запущен.
    pub pid: Option<u32>,
    /// Загруженные модели из `/api/ps`.
    pub loaded_models: Vec<LoadedModel>,
    /// Последняя ошибка (если была).
    pub last_error: Option<String>,
}

/// Запись о запущенном/известном инстансе.
#[derive(Debug, Clone)]
pub struct ManagedInstance {
    /// Профиль инстанса.
    pub profile: InstanceProfile,
    /// Текущий статус.
    pub status: ServerStatus,
    /// PID дочернего процесса.
    pub pid: Option<u32>,
    /// Файл логов процесса.
    pub log_path: PathBuf,
    /// Загруженные модели.
    pub loaded_models: Vec<LoadedModel>,
}

impl ManagedInstance {
    /// Преобразовать в снимок для UI/канала сообщений.
    pub fn snapshot(&self) -> InstanceSnapshot {
        InstanceSnapshot {
            profile_name: self.profile.name.clone(),
            status: self.status.clone(),
            pid: self.pid,
            loaded_models: self.loaded_models.clone(),
            last_error: match &self.status {
                ServerStatus::Error(msg) => Some(msg.clone()),
                _ => None,
            },
        }
    }
}

/// Дочерний процесс, которым владеет супервизор (для ожидания и reap).
struct RunningChild {
    child: Child,
}

/// Супервизор дочерних процессов Ollama.
///
/// Ответственность: запуск `ollama serve`, ожидание `/api/version`,
/// запись PID/логов, SIGTERM → SIGKILL, очистка осиротевших процессов.
pub struct Supervisor {
    binary: String,
    pid_dir: PathBuf,
    logs_dir: PathBuf,
    instances: BTreeMap<String, ManagedInstance>,
    children: BTreeMap<String, RunningChild>,
    events: Option<mpsc::UnboundedSender<AppMessage>>,
    ready_timeout: Duration,
    stop_timeout: Duration,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self::new(&AppConfig::default())
    }
}

impl Supervisor {
    /// Создать супервизор с путями из конфигурации.
    pub fn new(config: &AppConfig) -> Self {
        Self {
            binary: config.ollama_binary.clone(),
            pid_dir: config.pid_dir(),
            logs_dir: config.instance_logs_dir(),
            instances: BTreeMap::new(),
            children: BTreeMap::new(),
            events: None,
            ready_timeout: READY_TIMEOUT,
            stop_timeout: STOP_TIMEOUT,
        }
    }

    /// Подключить канал сообщений для уведомлений о смене статусов.
    pub fn set_event_tx(&mut self, tx: mpsc::UnboundedSender<AppMessage>) {
        self.events = Some(tx);
    }

    /// Список снимков всех известных инстансов.
    pub fn snapshots(&self) -> Vec<InstanceSnapshot> {
        self.instances
            .values()
            .map(ManagedInstance::snapshot)
            .collect()
    }

    /// Получить инстанс по имени профиля.
    pub fn instance(&self, profile_name: &str) -> Option<&ManagedInstance> {
        self.instances.get(profile_name)
    }

    /// Запустить инстанс по профилю.
    ///
    /// Проверяет профиль, занятость порта и наличие бинарника, запускает
    /// `ollama serve` с окружением профиля, пишет PID-файл и ждёт готовности
    /// через `/api/version`.
    pub async fn start(&mut self, profile: &InstanceProfile) -> AppResult<()> {
        profile.validate()?;

        if let Some(existing) = self.instances.get(&profile.name) {
            if existing.status.is_active() {
                return Err(process_error(format!(
                    "инстанс \"{}\" уже активен",
                    profile.name
                )));
            }
        }

        let log_path = self.log_path(&profile.name);
        self.instances.insert(
            profile.name.clone(),
            ManagedInstance {
                profile: profile.clone(),
                status: ServerStatus::Starting,
                pid: None,
                log_path: log_path.clone(),
                loaded_models: Vec::new(),
            },
        );
        self.emit();

        match check_port_busy(&profile.host, profile.port) {
            Ok(false) => {}
            Ok(true) => {
                let message = format!("порт {}:{} уже занят", profile.host, profile.port);
                return Err(self.mark_error(&profile.name, message));
            }
            Err(err) => {
                let message = format!(
                    "не удалось проверить порт {}:{}: {err}",
                    profile.host, profile.port
                );
                return Err(self.mark_error(&profile.name, message));
            }
        }

        let Some(binary) = find_ollama_binary(&self.binary) else {
            let message = format!("бинарник \"{}\" не найден в PATH", self.binary);
            return Err(self.mark_error(&profile.name, message));
        };

        if let Some(parent) = log_path.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                let message = format!(
                    "не удалось создать каталог логов {}: {err}",
                    parent.display()
                );
                return Err(self.mark_error(&profile.name, message));
            }
        }
        let log_file = match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            Ok(file) => file,
            Err(err) => {
                let message = format!(
                    "не удалось открыть лог-файл {}: {err}",
                    log_path.display()
                );
                return Err(self.mark_error(&profile.name, message));
            }
        };
        let stdout_file = match log_file.try_clone() {
            Ok(file) => file,
            Err(err) => {
                let message = format!("не удалось перенаправить stdout: {err}");
                return Err(self.mark_error(&profile.name, message));
            }
        };

        let mut command = Command::new(&binary);
        command.arg("serve").args(&profile.extra_args);

        // Убираем унаследованные переменные Ollama/GPU, чтобы профиль
        // полностью определял окружение дочернего процесса.
        for (key, _) in std::env::vars_os() {
            if let Some(name) = key.to_str() {
                if name.starts_with("OLLAMA_") || name == "CUDA_VISIBLE_DEVICES" {
                    command.env_remove(&key);
                }
            }
        }
        for (key, value) in profile.env_vars() {
            command.env(key, value);
        }
        if profile.gpu_index.is_none() {
            command.env("CUDA_VISIBLE_DEVICES", "");
        }

        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(log_file))
            .kill_on_drop(false);

        let child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                let message = format!("не удалось запустить {}: {err}", binary.display());
                return Err(self.mark_error(&profile.name, message));
            }
        };
        let Some(pid) = child.id() else {
            let message = "не удалось получить PID дочернего процесса".to_string();
            return Err(self.mark_error(&profile.name, message));
        };

        self.children
            .insert(profile.name.clone(), RunningChild { child });
        if let Some(instance) = self.instances.get_mut(&profile.name) {
            instance.pid = Some(pid);
        }
        if let Err(err) = self.write_pid_file(&profile.name, pid) {
            if let Some(mut running) = self.children.remove(&profile.name) {
                let _ = terminate_child(&mut running.child, Duration::from_secs(1)).await;
            }
            let message = format!("не удалось записать PID-файл: {err}");
            return Err(self.mark_error(&profile.name, message));
        }
        self.emit();
        tracing::info!(profile = %profile.name, pid, binary = %binary.display(), "запуск инстанса");

        // Ожидание готовности через /api/version.
        let client = OllamaClient::new(&profile.host, profile.port);
        let deadline = tokio::time::Instant::now() + self.ready_timeout;
        loop {
            let exited = if let Some(running) = self.children.get_mut(&profile.name) {
                match running.child.try_wait() {
                    Ok(status) => status,
                    Err(err) => {
                        tracing::warn!(profile = %profile.name, error = %err, "try_wait дочернего процесса");
                        None
                    }
                }
            } else {
                None
            };
            if let Some(status) = exited {
                self.children.remove(&profile.name);
                self.remove_pid_file(&profile.name);
                if let Some(instance) = self.instances.get_mut(&profile.name) {
                    instance.pid = None;
                    instance.loaded_models.clear();
                }
                let code = status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "сигнал".to_string());
                let message = format!("процесс завершился до готовности (код {code})");
                return Err(self.mark_error(&profile.name, message));
            }

            if tokio::time::Instant::now() >= deadline {
                self.abort_start(&profile.name).await;
                let message = format!(
                    "инстанс не ответил на /api/version за {} с",
                    self.ready_timeout.as_secs()
                );
                return Err(self.mark_error(&profile.name, message));
            }

            let remaining = deadline - tokio::time::Instant::now();
            let probe_timeout = remaining.min(Duration::from_millis(750));
            if matches!(
                tokio::time::timeout(probe_timeout, client.version()).await,
                Ok(Ok(_))
            ) {
                if let Some(instance) = self.instances.get_mut(&profile.name) {
                    instance.status = ServerStatus::Running;
                    instance.pid = Some(pid);
                }
                self.emit();
                tracing::info!(profile = %profile.name, pid, "инстанс готов");
                return Ok(());
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Остановить инстанс: SIGTERM, затем SIGKILL при необходимости.
    pub async fn stop(&mut self, profile_name: &str) -> AppResult<()> {
        let Some(instance) = self.instances.get(profile_name) else {
            return Ok(());
        };

        let has_child = self.children.contains_key(profile_name);
        if instance.status == ServerStatus::Stopped && !has_child && instance.pid.is_none() {
            self.remove_pid_file(profile_name);
            return Ok(());
        }
        // Ошибка без живого процесса — просто сбрасываем статус.
        if matches!(instance.status, ServerStatus::Error(_))
            && !has_child
            && instance.pid.is_none()
        {
            self.remove_pid_file(profile_name);
            self.set_status(profile_name, ServerStatus::Stopped);
            self.emit();
            return Ok(());
        }

        self.set_status(profile_name, ServerStatus::Stopping);
        self.emit();

        let result = if let Some(mut running) = self.children.remove(profile_name) {
            terminate_child(&mut running.child, self.stop_timeout).await
        } else if let Some(pid) = self.instances.get(profile_name).and_then(|inst| inst.pid) {
            terminate_pid(pid, self.stop_timeout).await
        } else {
            Ok(())
        };

        self.remove_pid_file(profile_name);

        if let Err(err) = result {
            let message = format!("ошибка остановки: {err}");
            return Err(self.mark_error(profile_name, message));
        }

        if let Some(instance) = self.instances.get_mut(profile_name) {
            instance.status = ServerStatus::Stopped;
            instance.pid = None;
            instance.loaded_models.clear();
        }
        self.emit();
        tracing::info!(profile = profile_name, "инстанс остановлен");
        Ok(())
    }

    /// Перезапустить инстанс: остановить (если запущен) и запустить заново.
    pub async fn restart(&mut self, profile: &InstanceProfile) -> AppResult<()> {
        self.stop(&profile.name).await?;
        self.start(profile).await
    }

    /// Выгрузить модель из инстанса (`keep_alive: 0` через `/api/generate`).
    pub async fn unload_model(&mut self, profile_name: &str, model: &str) -> AppResult<()> {
        let Some(instance) = self.instances.get(profile_name) else {
            return Err(process_error(format!(
                "инстанс \"{profile_name}\" не найден"
            )));
        };
        if !matches!(instance.status, ServerStatus::Running) {
            return Err(process_error(format!(
                "инстанс \"{profile_name}\" не запущен"
            )));
        }

        let url = format!("{}/api/generate", instance.profile.base_url());
        let payload = serde_json::json!({
            "model": model,
            "keep_alive": 0
        });
        let http = reqwest::Client::new();
        let resp = http.post(&url).json(&payload).send().await?;
        if !resp.status().is_success() {
            return Err(AppError::Http(resp.error_for_status().unwrap_err()));
        }

        if let Some(instance) = self.instances.get_mut(profile_name) {
            instance.loaded_models.retain(|item| item.name != model);
        }
        self.emit();
        tracing::info!(profile = profile_name, model, "модель выгружена");
        Ok(())
    }

    /// Обновить снимки: проверить живость процессов и загруженные модели `/api/ps`.
    pub async fn refresh(&mut self) -> Vec<InstanceSnapshot> {
        let names: Vec<String> = self.instances.keys().cloned().collect();

        for name in &names {
            let exited = if let Some(running) = self.children.get_mut(name) {
                match running.child.try_wait() {
                    Ok(status) => status,
                    Err(err) => {
                        tracing::warn!(profile = %name, error = %err, "try_wait при обновлении");
                        None
                    }
                }
            } else {
                None
            };

            if let Some(status) = exited {
                self.children.remove(name);
                self.remove_pid_file(name);
                if let Some(instance) = self.instances.get_mut(name) {
                    instance.pid = None;
                    instance.loaded_models.clear();
                    if instance.status == ServerStatus::Stopping {
                        instance.status = ServerStatus::Stopped;
                    } else {
                        let code = status
                            .code()
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| "сигнал".to_string());
                        instance.status =
                            ServerStatus::Error(format!("процесс завершился (код {code})"));
                    }
                }
            }
        }

        let running: Vec<(String, InstanceProfile)> = self
            .instances
            .iter()
            .filter(|(_, instance)| instance.status == ServerStatus::Running)
            .map(|(name, instance)| (name.clone(), instance.profile.clone()))
            .collect();

        for (name, profile) in running {
            let client = OllamaClient::new(&profile.host, profile.port);
            if let Ok(Ok(models)) = tokio::time::timeout(PS_TIMEOUT, client.ps()).await {
                if let Some(instance) = self.instances.get_mut(&name) {
                    instance.loaded_models = models;
                }
            }
        }

        self.snapshots()
    }

    /// Проверить и остановить осиротевшие процессы по сохранённым PID-файлам.
    pub async fn cleanup_orphans(&mut self) -> AppResult<()> {
        let entries = match fs::read_dir(&self.pid_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(AppError::Io(err)),
        };

        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    tracing::warn!(error = %err, "чтение записи каталога PID");
                    continue;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("pid") {
                continue;
            }

            let raw = match fs::read_to_string(&path) {
                Ok(raw) => raw,
                Err(err) => {
                    tracing::warn!(path = ?path, error = %err, "не удалось прочитать PID-файл");
                    let _ = fs::remove_file(&path);
                    continue;
                }
            };
            let Ok(pid) = raw.trim().parse::<u32>() else {
                tracing::warn!(path = ?path, "некорректный PID-файл, удаляется");
                let _ = fs::remove_file(&path);
                continue;
            };
            let profile = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("?")
                .to_string();

            if !process_is_alive(pid) {
                let _ = fs::remove_file(&path);
                continue;
            }
            if !is_ollama_process(pid, &self.binary) {
                tracing::warn!(
                    pid,
                    profile = %profile,
                    "PID-файл указывает на посторонний процесс; файл удаляется"
                );
                let _ = fs::remove_file(&path);
                continue;
            }

            tracing::info!(pid, profile = %profile, "остановка осиротевшего инстанса");
            if let Err(err) = terminate_pid(pid, self.stop_timeout).await {
                tracing::warn!(pid, error = %err, "не удалось остановить осиротевший процесс");
            }
            let _ = fs::remove_file(&path);
        }
        Ok(())
    }

    /// Вернуть последние строки лога инстанса.
    pub fn log_tail(&self, profile_name: &str, lines: usize) -> Vec<String> {
        let path = self
            .instances
            .get(profile_name)
            .map(|instance| instance.log_path.clone())
            .unwrap_or_else(|| self.default_log_path(profile_name));
        read_last_lines(&path, lines)
    }

    fn emit(&self) {
        if let Some(tx) = &self.events {
            let _ = tx.send(AppMessage::InstancesUpdated(self.snapshots()));
        }
    }

    fn set_status(&mut self, profile_name: &str, status: ServerStatus) {
        if let Some(instance) = self.instances.get_mut(profile_name) {
            if matches!(status, ServerStatus::Error(_)) {
                instance.pid = None;
                instance.loaded_models.clear();
            }
            instance.status = status;
        }
    }

    fn mark_error(&mut self, profile_name: &str, message: String) -> AppError {
        self.set_status(profile_name, ServerStatus::Error(message.clone()));
        self.emit();
        tracing::warn!(profile = profile_name, error = %message, "ошибка инстанса");
        process_error(message)
    }

    async fn abort_start(&mut self, profile_name: &str) {
        if let Some(mut running) = self.children.remove(profile_name) {
            let _ = terminate_child(&mut running.child, self.stop_timeout).await;
        } else if let Some(pid) = self.instances.get(profile_name).and_then(|inst| inst.pid) {
            let _ = terminate_pid(pid, self.stop_timeout).await;
        }
        self.remove_pid_file(profile_name);
        if let Some(instance) = self.instances.get_mut(profile_name) {
            instance.pid = None;
            instance.loaded_models.clear();
        }
    }

    fn default_log_path(&self, profile_name: &str) -> PathBuf {
        self.logs_dir
            .join(format!("{}.log", sanitize_name(profile_name)))
    }

    fn log_path(&self, profile_name: &str) -> PathBuf {
        self.instances
            .get(profile_name)
            .map(|instance| instance.log_path.clone())
            .unwrap_or_else(|| self.default_log_path(profile_name))
    }

    fn pid_path(&self, profile_name: &str) -> PathBuf {
        self.pid_dir
            .join(format!("{}.pid", sanitize_name(profile_name)))
    }

    fn write_pid_file(&self, profile_name: &str, pid: u32) -> AppResult<()> {
        let path = self.pid_path(profile_name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, format!("{pid}\n"))?;
        Ok(())
    }

    fn remove_pid_file(&self, profile_name: &str) {
        let path = self.pid_path(profile_name);
        if let Err(err) = fs::remove_file(&path) {
            if err.kind() != io::ErrorKind::NotFound {
                tracing::warn!(path = ?path, error = %err, "удаление PID-файла");
            }
        }
    }
}

fn process_error(message: impl Into<String>) -> AppError {
    AppError::Io(io::Error::new(io::ErrorKind::Other, message.into()))
}

/// Безопасное имя файла для профиля (без разделителей пути).
fn sanitize_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.trim_matches('.').is_empty() {
        "instance".to_string()
    } else {
        sanitized
    }
}

/// Проверить, занят ли TCP-порт на хосте.
fn check_port_busy(host: &str, port: u16) -> io::Result<bool> {
    match TcpListener::bind((host, port)) {
        Ok(listener) => {
            drop(listener);
            Ok(false)
        }
        Err(err) if err.kind() == io::ErrorKind::AddrInUse => Ok(true),
        Err(err) => Err(err),
    }
}

/// Отправить сигнал процессу; `false`, если процесс уже не существует.
fn send_signal(pid: u32, signal: Signal) -> AppResult<bool> {
    if pid == 0 || pid > i32::MAX as u32 {
        return Ok(false);
    }
    match kill(Pid::from_raw(pid as i32), signal) {
        Ok(()) => Ok(true),
        Err(nix::errno::Errno::ESRCH) => Ok(false),
        Err(err) => Err(process_error(format!("kill({pid}, {signal:?}): {err}"))),
    }
}

/// Дождаться завершения дочернего процесса с таймаутом (без `SIGKILL`).
async fn wait_child_exit(child: &mut Child, timeout: Duration) -> AppResult<bool> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        match child.try_wait()? {
            Some(_) => return Ok(true),
            None => {
                if tokio::time::Instant::now() >= deadline {
                    return Ok(false);
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    }
}

/// Корректно остановить дочерний процесс: `SIGTERM`, затем `SIGKILL`.
async fn terminate_child(child: &mut Child, timeout: Duration) -> AppResult<()> {
    let pid = child.id();
    if let Some(pid) = pid {
        let _ = send_signal(pid, Signal::SIGTERM)?;
    }
    if wait_child_exit(child, timeout).await? {
        return Ok(());
    }
    if let Some(pid) = pid {
        let _ = send_signal(pid, Signal::SIGKILL)?;
    }
    let _ = wait_child_exit(child, KILL_WAIT).await?;
    Ok(())
}

/// Проверить, жив ли процесс (зомби считается завершённым).
fn process_is_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        if let Some(pos) = stat.rfind(')') {
            let rest = stat.get(pos + 1..).unwrap_or("").trim_start();
            return !rest.starts_with('Z') && !rest.starts_with('X');
        }
        return true;
    }
    kill(Pid::from_raw(pid as i32), None::<Signal>).is_ok()
}

/// Проверить, что процесс — наш `ollama serve` (по `/proc/<pid>/cmdline`).
fn is_ollama_process(pid: u32, binary: &str) -> bool {
    let Ok(bytes) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    if bytes.is_empty() {
        return false;
    }
    let cmdline = String::from_utf8_lossy(&bytes).replace('\0', " ");
    let binary_name = Path::new(binary)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(binary);
    let has_binary = (!binary_name.is_empty() && cmdline.contains(binary_name))
        || cmdline.contains("ollama");
    has_binary && cmdline.contains("serve")
}

/// Дождаться завершения процесса по PID с таймаутом.
async fn wait_pid_exit(pid: u32, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if !process_is_alive(pid) {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Остановить процесс по PID: `SIGTERM`, затем `SIGKILL`.
async fn terminate_pid(pid: u32, timeout: Duration) -> AppResult<()> {
    let _ = send_signal(pid, Signal::SIGTERM)?;
    if wait_pid_exit(pid, timeout).await {
        return Ok(());
    }
    let _ = send_signal(pid, Signal::SIGKILL)?;
    let _ = wait_pid_exit(pid, KILL_WAIT).await;
    Ok(())
}

/// Прочитать последние `max_lines` строк файла (без загрузки всего файла).
fn read_last_lines(path: &Path, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = len.saturating_sub(LOG_TAIL_BYTES);
    if start > 0 {
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Vec::new();
        }
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if start > 0 && !lines.is_empty() {
        // Первая строка может быть обрезана с середины.
        lines.remove(0);
    }
    if lines.len() > max_lines {
        lines.drain(0..lines.len() - max_lines);
    }
    lines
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
                .map(|duration| duration.as_nanos())
                .unwrap_or_default();
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "ollama_manager_supervisor_{nanos}_{}_{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn test_config(dir: &Path, binary: &str) -> AppConfig {
        AppConfig {
            models_dir: dir.join("models"),
            state_dir: dir.join("state"),
            profiles_file: dir.join("profiles.toml"),
            log_file: dir.join("app.log"),
            ollama_binary: binary.to_string(),
            ..AppConfig::default()
        }
    }

    fn test_profile(name: &str, port: u16, models_dir: PathBuf) -> InstanceProfile {
        InstanceProfile {
            name: name.to_string(),
            gpu_index: None,
            port,
            host: "127.0.0.1".to_string(),
            models_dir,
            ..Default::default()
        }
    }

    fn free_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    }

    #[cfg(unix)]
    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn status_labels_and_activity() {
        assert_eq!(ServerStatus::Stopped.label(), "stopped");
        assert_eq!(ServerStatus::Starting.label(), "starting");
        assert_eq!(ServerStatus::Running.label(), "running");
        assert_eq!(ServerStatus::Stopping.label(), "stopping");
        assert_eq!(ServerStatus::Error("x".into()).label(), "error");
        assert!(!ServerStatus::Stopped.is_active());
        assert!(ServerStatus::Starting.is_active());
        assert!(ServerStatus::Running.is_active());
        assert!(ServerStatus::Stopping.is_active());
        assert!(!ServerStatus::Error("x".into()).is_active());
    }

    #[tokio::test]
    async fn stop_terminates_child_sleep() {
        let temp = TempDir::new();
        let config = test_config(&temp.0, "ollama");
        let mut supervisor = Supervisor::new(&config);
        let child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .spawn()
            .expect("запустить sleep");
        let pid = child.id().expect("PID sleep");
        let profile = test_profile("sleepy", 11434, temp.0.join("models"));
        let log_path = supervisor.default_log_path("sleepy");
        supervisor.instances.insert(
            "sleepy".to_string(),
            ManagedInstance {
                profile,
                status: ServerStatus::Running,
                pid: Some(pid),
                log_path,
                loaded_models: Vec::new(),
            },
        );
        supervisor
            .children
            .insert("sleepy".to_string(), RunningChild { child });
        supervisor.write_pid_file("sleepy", pid).unwrap();

        supervisor.stop("sleepy").await.unwrap();

        let instance = supervisor.instance("sleepy").unwrap();
        assert_eq!(instance.status, ServerStatus::Stopped);
        assert_eq!(instance.pid, None);
        assert!(!supervisor.pid_path("sleepy").exists());
    }

    #[tokio::test]
    async fn stop_is_noop_for_unknown_instance() {
        let temp = TempDir::new();
        let config = test_config(&temp.0, "ollama");
        let mut supervisor = Supervisor::new(&config);
        supervisor.stop("missing").await.unwrap();
        assert!(supervisor.instance("missing").is_none());
    }

    #[tokio::test]
    async fn start_rejects_busy_port_and_sets_error() {
        let temp = TempDir::new();
        let config = test_config(&temp.0, "ollama");
        let mut supervisor = Supervisor::new(&config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let profile = test_profile("busy", port, temp.0.join("models"));

        let err = supervisor.start(&profile).await.unwrap_err();
        assert!(err.to_string().contains("занят"), "ошибка: {err}");
        let instance = supervisor.instance("busy").unwrap();
        match &instance.status {
            ServerStatus::Error(message) => assert!(message.contains("занят")),
            other => panic!("ожидался Error, получено: {other:?}"),
        }
        assert_eq!(instance.pid, None);
        drop(listener);
    }

    #[tokio::test]
    async fn start_missing_binary_sets_error() {
        let temp = TempDir::new();
        let config = test_config(&temp.0, "ollama-manager-missing-binary-xyz");
        let mut supervisor = Supervisor::new(&config);
        let profile = test_profile("missing", free_port(), temp.0.join("models"));

        let err = supervisor.start(&profile).await.unwrap_err();
        assert!(err.to_string().contains("не найден"), "ошибка: {err}");
        match &supervisor.instance("missing").unwrap().status {
            ServerStatus::Error(message) => assert!(message.contains("не найден")),
            other => panic!("ожидался Error, получено: {other:?}"),
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn start_early_exit_sets_error_and_cleans_pid_file() {
        let temp = TempDir::new();
        let script = write_script(
            &temp.0.join("bin"),
            "ollama",
            "#!/bin/sh\nexit 7\n",
        );
        let config = test_config(&temp.0, script.to_str().unwrap());
        let mut supervisor = Supervisor::new(&config);
        let profile = test_profile("exits", free_port(), temp.0.join("models"));

        let err = supervisor.start(&profile).await.unwrap_err();
        assert!(err.to_string().contains("завершился"), "ошибка: {err}");
        let instance = supervisor.instance("exits").unwrap();
        match &instance.status {
            ServerStatus::Error(message) => assert!(message.contains("завершился")),
            other => panic!("ожидался Error, получено: {other:?}"),
        }
        assert_eq!(instance.pid, None);
        assert!(!supervisor.pid_path("exits").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cleanup_orphans_terminates_fake_ollama() {
        let temp = TempDir::new();
        let script = write_script(
            &temp.0.join("bin"),
            "ollama",
            "#!/bin/bash\nexec -a \"ollama serve\" sleep 30\n",
        );
        let config = test_config(&temp.0, "ollama");
        fs::create_dir_all(config.pid_dir()).unwrap();

        let mut child = Command::new(&script)
            .arg("serve")
            .stdin(Stdio::null())
            .spawn()
            .expect("запустить фейковый ollama");
        let pid = child.id().expect("PID");
        fs::write(config.pid_dir().join("orphan.pid"), format!("{pid}\n")).unwrap();

        let mut supervisor = Supervisor::new(&config);
        supervisor.cleanup_orphans().await.unwrap();

        assert!(!config.pid_dir().join("orphan.pid").exists());
        let status = tokio::time::timeout(Duration::from_secs(3), child.wait())
            .await
            .expect("процесс должен завершиться")
            .unwrap();
        assert!(!status.success());
    }

    #[tokio::test]
    async fn cleanup_orphans_removes_stale_pidfile_without_killing_unrelated() {
        let temp = TempDir::new();
        let config = test_config(&temp.0, "ollama");
        fs::create_dir_all(config.pid_dir()).unwrap();

        let mut child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .spawn()
            .expect("запустить sleep");
        let pid = child.id().expect("PID");
        fs::write(config.pid_dir().join("other.pid"), format!("{pid}\n")).unwrap();

        let mut supervisor = Supervisor::new(&config);
        supervisor.cleanup_orphans().await.unwrap();

        assert!(!config.pid_dir().join("other.pid").exists());
        assert!(child.try_wait().unwrap().is_none(), "посторонний процесс не должен завершаться");
        let _ = child.kill().await;
        let _ = child.wait().await;
    }

    #[test]
    fn log_tail_returns_last_lines_and_handles_missing_file() {
        let temp = TempDir::new();
        let config = test_config(&temp.0, "ollama");
        let supervisor = Supervisor::new(&config);
        assert!(supervisor.log_tail("demo", 5).is_empty());

        fs::create_dir_all(config.instance_logs_dir()).unwrap();
        let path = config.instance_logs_dir().join("demo.log");
        fs::write(&path, "one\ntwo\nthree\nfour\nfive\n").unwrap();

        assert_eq!(
            supervisor.log_tail("demo", 3),
            vec!["three".to_string(), "four".to_string(), "five".to_string()]
        );
        assert_eq!(supervisor.log_tail("demo", 10).len(), 5);
    }

    #[test]
    fn sanitize_name_removes_path_separators() {
        assert_eq!(sanitize_name("a/b c"), "a_b_c");
        assert_eq!(sanitize_name(".."), "instance");
        assert_eq!(sanitize_name("instance-1"), "instance-1");
    }
}
