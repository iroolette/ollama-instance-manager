//! Обнаружение GPU и метрик через NVML.
//!
//! Каркас: структуры и сигнатуры готовы, реальный опрос NVML будет
//! добавлен на этапе реализации модуля `gpu`.

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Информация о видеокарте NVIDIA.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuInfo {
    /// Индекс устройства в NVML / `CUDA_VISIBLE_DEVICES`.
    pub index: u32,
    /// Имя GPU.
    pub name: String,
    /// Общий объём VRAM, МиБ.
    pub total_vram_mb: u64,
    /// Занятый объём VRAM, МиБ.
    pub used_vram_mb: u64,
    /// Свободный объём VRAM, МиБ.
    pub free_vram_mb: u64,
    /// Температура ядра, °C (если доступна).
    pub temperature_c: Option<u32>,
    /// Загрузка ядра GPU, % (если доступна).
    pub utilization_percent: Option<u32>,
}

impl GpuInfo {
    /// Процент занятой VRAM (0..=100).
    pub fn vram_usage_percent(&self) -> u16 {
        if self.total_vram_mb == 0 {
            return 0;
        }
        ((self.used_vram_mb as u128 * 100) / self.total_vram_mb as u128) as u16
    }
}

/// Обнаружить NVIDIA GPU через NVML.
///
/// Заглушка каркаса: возвращает пустой список без обращения к NVML.
/// При реализации: инициализация `nvml_wrapper::Nvml`, обход устройств,
/// преобразование ошибок в `AppError::Gpu`.
pub fn detect_gpus() -> AppResult<Vec<GpuInfo>> {
    tracing::debug!("gpu::detect_gpus: заглушка каркаса");
    Ok(Vec::new())
}

/// Проверить доступность NVML (заглушка каркаса).
pub fn nvml_available() -> AppResult<bool> {
    // Ссылка на тип NVML фиксирует зависимость до реализации этапа `gpu`.
    let _ = std::any::type_name::<nvml_wrapper::Nvml>();
    let _ = AppError::Gpu;
    Ok(false)
}
