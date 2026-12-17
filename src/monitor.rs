//! Периодический фоновый опрос GPU и инстансов.

use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::app::AppMessage;
use crate::error::AppError;
use crate::gpu;

/// Запустить фоновую задачу мониторинга.
///
/// Каждый интервал опрашивает GPU через `gpu::detect_gpus` (в
/// `spawn_blocking`, чтобы не блокировать runtime) и отправляет
/// `AppMessage::GpuUpdated` в канал `tx`. Опрос инстансов и `/api/ps`
/// будет добавлен на этапе `monitor`.
pub fn spawn(tx: mpsc::UnboundedSender<AppMessage>, interval: Duration) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval.max(Duration::from_millis(100)));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            ticker.tick().await;

            let result = tokio::task::spawn_blocking(gpu::detect_gpus).await;
            let msg = match result {
                Ok(Ok(gpus)) => AppMessage::GpuUpdated(gpus),
                Ok(Err(AppError::Gpu(message))) => AppMessage::GpuError(message),
                Ok(Err(err)) => AppMessage::Error(err.to_string()),
                Err(err) => AppMessage::Error(format!("задача мониторинга: {err}")),
            };

            if tx.send(msg).is_err() {
                break;
            }
        }
    })
}
