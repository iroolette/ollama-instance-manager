//! `ollama-manager` — TUI-утилита управления несколькими инстансами Ollama.
//!
//! Каркас: логирование строго в файл, настройка терминала, panic-hook
//! восстановления экрана и запуск главного асинхронного цикла.

// Публичные структуры и сигнатуры модулей зарезервированы под следующие этапы
// из PLAN.md и ещё не вызываются из TUI-каркаса.
#![allow(dead_code)]

mod app;
mod config;
mod error;
mod gpu;
mod i18n;
mod models;
mod monitor;
mod ollama;
mod profiles;
mod supervisor;
mod ui;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::panic;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc;

use crate::config::AppConfig;
use crate::error::AppResult;
use crate::ui::setup::TuiTerminal;

/// Общий writer для tracing_subscriber: пишет только в лог-файл.
#[derive(Clone)]
struct SharedLogFile(Arc<Mutex<File>>);

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SharedLogFile {
    type Writer = SharedLogFile;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl Write for SharedLogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut file = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut file = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        file.flush()
    }
}

/// Инициализировать tracing с выводом только в файл (никогда в stdout/stderr).
fn init_logging(path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let writer = SharedLogFile(Arc::new(Mutex::new(file)));
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .try_init()
        .map_err(|err| anyhow::anyhow!("не удалось инициализировать логирование: {err}"))?;
    Ok(())
}

/// Установить panic-hook, восстанавливающий терминал перед выводом паники.
fn install_panic_hook() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        ui::setup::emergency_restore();
        previous(info);
    }));
}

/// Запустить приложение: канал сообщений, монитор, главный цикл.
async fn run(terminal: &mut TuiTerminal, config: AppConfig) -> AppResult<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let interval = Duration::from_millis(config.refresh_interval_ms);
    let monitor_handle = monitor::spawn(tx.clone(), config.clone(), interval);
    let mut app = app::App::new(config, tx);

    let result = app::run(terminal, &mut app, &mut rx).await;

    monitor_handle.abort();
    result
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut config = AppConfig::load()?;
    config.auto_detect_models_dir()?;
    config.ensure_dirs()?;
    init_logging(&config.log_file)?;
    install_panic_hook();

    tracing::info!("запуск ollama-manager");
    let mut terminal = ui::setup::init()?;

    let run_result = run(&mut terminal, config).await;
    let restore_result = ui::setup::restore(&mut terminal);

    if let Err(error) = &run_result {
        tracing::error!(%error, "ошибка выполнения приложения");
    }
    restore_result?;
    run_result?;

    tracing::info!("завершение работы ollama-manager");
    Ok(())
}
