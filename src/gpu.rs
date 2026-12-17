//! Обнаружение GPU и метрик через NVML.
//!
//! Инициализация NVML кэшируется на время жизни процесса. Если библиотека
//! NVML или драйвер NVIDIA отсутствуют, возвращается понятная ошибка
//! `AppError::Gpu` без паники — TUI продолжает работать.

use std::sync::OnceLock;

use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::error::NvmlError;
use nvml_wrapper::Nvml;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Байт в одном МиБ.
const BYTES_PER_MIB: u64 = 1024 * 1024;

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
    /// Процент занятой VRAM (0..=100). При `total_vram_mb == 0` возвращает 0.
    pub fn vram_usage_percent(&self) -> u16 {
        if self.total_vram_mb == 0 {
            return 0;
        }
        let percent = (self.used_vram_mb as u128 * 100) / self.total_vram_mb as u128;
        percent.min(100) as u16
    }
}

/// Сырые метрики одного устройства до перевода байт в МиБ и нормализации.
///
/// Выделено отдельно, чтобы преобразование можно было тестировать без GPU.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawGpuMetrics {
    name: String,
    total_bytes: u64,
    used_bytes: u64,
    free_bytes: u64,
    temperature_c: Option<u32>,
    utilization_percent: Option<u32>,
}

impl RawGpuMetrics {
    fn into_gpu_info(self, index: u32) -> GpuInfo {
        GpuInfo {
            index,
            name: self.name,
            total_vram_mb: bytes_to_mib(self.total_bytes),
            used_vram_mb: bytes_to_mib(self.used_bytes),
            free_vram_mb: bytes_to_mib(self.free_bytes),
            temperature_c: self.temperature_c,
            utilization_percent: self.utilization_percent.map(normalize_percent),
        }
    }
}

/// Перевести байты в МиБ (округление вниз).
fn bytes_to_mib(bytes: u64) -> u64 {
    bytes / BYTES_PER_MIB
}

/// Ограничить процент значением 0..=100.
fn normalize_percent(percent: u32) -> u32 {
    percent.min(100)
}

/// Человекочитаемое описание ошибки NVML для UI и логов.
fn nvml_error_message(err: &NvmlError) -> String {
    match err {
        NvmlError::LibraryNotFound => {
            "библиотека NVML (libnvidia-ml.so) не найдена — проверьте установку драйвера NVIDIA"
                .to_string()
        }
        NvmlError::DriverNotLoaded => {
            "драйвер NVIDIA не загружен или ядро драйвера недоступно".to_string()
        }
        NvmlError::NoPermission => {
            "нет прав доступа к NVML (проверьте пользователя и cgroups)".to_string()
        }
        NvmlError::LibRmVersionMismatch => {
            "версия библиотеки NVML не совпадает с версией драйвера NVIDIA".to_string()
        }
        NvmlError::GpuLost => "GPU потеряна или недоступна".to_string(),
        NvmlError::FunctionNotFound => "в библиотеке NVML не найдена нужная функция".to_string(),
        _ => format!("ошибка NVML: {err}"),
    }
}

/// Преобразовать `NvmlError` в `AppError::Gpu` с понятным сообщением.
fn map_nvml_error(err: &NvmlError) -> AppError {
    AppError::Gpu(nvml_error_message(err))
}

/// Инициализировать NVML один раз и вернуть общий экземпляр.
fn shared_nvml() -> AppResult<&'static Nvml> {
    static NVML: OnceLock<Nvml> = OnceLock::new();

    if let Some(nvml) = NVML.get() {
        return Ok(nvml);
    }

    let nvml = Nvml::init().map_err(|err| map_nvml_error(&err))?;
    // При гонке двух потоков второй экземпляр просто отбрасывается,
    // а возвращается уже сохранённый в OnceLock.
    let _ = NVML.set(nvml);
    NVML.get()
        .ok_or_else(|| AppError::Gpu("NVML не инициализирован".to_string()))
}

/// Прочитать метрики одного устройства по индексу.
fn read_gpu(nvml: &Nvml, index: u32) -> AppResult<GpuInfo> {
    let device = nvml
        .device_by_index(index)
        .map_err(|err| map_nvml_error(&err))?;

    let name = match device.name() {
        Ok(name) if !name.trim().is_empty() => name,
        Ok(_) => format!("NVIDIA GPU {index}"),
        Err(err) => {
            tracing::debug!(index, %err, "не удалось прочитать имя GPU");
            format!("NVIDIA GPU {index}")
        }
    };

    let memory = device.memory_info().map_err(|err| map_nvml_error(&err))?;

    let temperature_c = match device.temperature(TemperatureSensor::Gpu) {
        Ok(temp) => Some(temp),
        Err(NvmlError::NotSupported) => None,
        Err(err) => {
            tracing::debug!(index, %err, "температура GPU недоступна");
            None
        }
    };

    let utilization_percent = match device.utilization_rates() {
        Ok(utilization) => Some(normalize_percent(utilization.gpu)),
        Err(NvmlError::NotSupported) => None,
        Err(err) => {
            tracing::debug!(index, %err, "загрузка GPU недоступна");
            None
        }
    };

    let raw = RawGpuMetrics {
        name,
        total_bytes: memory.total,
        used_bytes: memory.used,
        free_bytes: memory.free,
        temperature_c,
        utilization_percent,
    };
    Ok(raw.into_gpu_info(index))
}

/// Собрать метрики всех видимых устройств NVML.
fn collect_gpus(nvml: &Nvml) -> AppResult<Vec<GpuInfo>> {
    let count = nvml.device_count().map_err(|err| map_nvml_error(&err))?;
    let mut gpus = Vec::with_capacity(count as usize);
    let mut first_error: Option<AppError> = None;

    for index in 0..count {
        match read_gpu(nvml, index) {
            Ok(gpu) => gpus.push(gpu),
            Err(err) => {
                tracing::warn!(index, %err, "не удалось прочитать метрики GPU");
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }

    if gpus.is_empty() && count > 0 {
        return Err(first_error.unwrap_or_else(|| {
            AppError::Gpu("NVML не вернул данные ни по одному GPU".to_string())
        }));
    }

    Ok(gpus)
}

/// Обнаружить NVIDIA GPU через NVML и прочитать их метрики.
///
/// Возвращает `Ok(Vec::new())`, если NVML доступен, но устройств нет.
/// При отсутствии библиотеки NVML, драйвера или прав доступа возвращает
/// `Err(AppError::Gpu("..."))` с понятным описанием причины.
pub fn detect_gpus() -> AppResult<Vec<GpuInfo>> {
    let nvml = shared_nvml()?;
    collect_gpus(nvml)
}

/// Проверить доступность NVML и драйвера NVIDIA.
///
/// `Ok(true)` — NVML инициализирован, `Ok(false)` — библиотека/драйвер
/// отсутствуют или недоступны; прочие ошибки пробрасываются.
pub fn nvml_available() -> AppResult<bool> {
    match shared_nvml() {
        Ok(_) => Ok(true),
        Err(AppError::Gpu(_)) => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_to_mib_converts_with_floor() {
        assert_eq!(bytes_to_mib(0), 0);
        assert_eq!(bytes_to_mib(BYTES_PER_MIB), 1);
        assert_eq!(bytes_to_mib(8 * 1024 * BYTES_PER_MIB), 8 * 1024);
        assert_eq!(bytes_to_mib(BYTES_PER_MIB + 123), 1);
    }

    #[test]
    fn raw_metrics_convert_to_gpu_info() {
        let raw = RawGpuMetrics {
            name: "NVIDIA GeForce RTX 4090".to_string(),
            total_bytes: 24 * 1024 * BYTES_PER_MIB,
            used_bytes: 6 * 1024 * BYTES_PER_MIB,
            free_bytes: 18 * 1024 * BYTES_PER_MIB,
            temperature_c: Some(52),
            utilization_percent: Some(37),
        };
        let info = raw.into_gpu_info(2);

        assert_eq!(info.index, 2);
        assert_eq!(info.name, "NVIDIA GeForce RTX 4090");
        assert_eq!(info.total_vram_mb, 24 * 1024);
        assert_eq!(info.used_vram_mb, 6 * 1024);
        assert_eq!(info.free_vram_mb, 18 * 1024);
        assert_eq!(info.temperature_c, Some(52));
        assert_eq!(info.utilization_percent, Some(37));
        assert_eq!(info.vram_usage_percent(), 25);
    }

    #[test]
    fn optional_metrics_none_and_utilization_clamped() {
        let raw = RawGpuMetrics {
            name: "GPU".to_string(),
            total_bytes: 1024 * BYTES_PER_MIB,
            used_bytes: 2 * 1024 * BYTES_PER_MIB,
            free_bytes: 0,
            temperature_c: None,
            utilization_percent: Some(150),
        };
        let info = raw.into_gpu_info(0);

        assert_eq!(info.temperature_c, None);
        assert_eq!(info.utilization_percent, Some(100));
        assert_eq!(info.vram_usage_percent(), 100);
    }

    #[test]
    fn vram_usage_percent_handles_zero_and_empty() {
        let base = GpuInfo {
            index: 0,
            name: "GPU".to_string(),
            total_vram_mb: 0,
            used_vram_mb: 0,
            free_vram_mb: 0,
            temperature_c: None,
            utilization_percent: None,
        };
        assert_eq!(base.vram_usage_percent(), 0);

        let half = GpuInfo {
            total_vram_mb: 1000,
            used_vram_mb: 500,
            ..base.clone()
        };
        assert_eq!(half.vram_usage_percent(), 50);
    }

    #[test]
    fn nvml_error_messages_cover_missing_library_and_driver() {
        let lib_msg = nvml_error_message(&NvmlError::LibraryNotFound);
        assert!(lib_msg.contains("NVML"));
        assert!(lib_msg.contains("не найдена"));

        let driver_msg = nvml_error_message(&NvmlError::DriverNotLoaded);
        assert!(driver_msg.contains("драйвер"));
        assert!(driver_msg.contains("не загружен"));

        let perm_msg = nvml_error_message(&NvmlError::NoPermission);
        assert!(perm_msg.contains("прав"));

        let mismatch_msg = nvml_error_message(&NvmlError::LibRmVersionMismatch);
        assert!(mismatch_msg.contains("не совпадает"));

        let unknown_msg = nvml_error_message(&NvmlError::Unknown);
        assert!(unknown_msg.contains("ошибка NVML"));
    }

    #[test]
    fn map_nvml_error_wraps_into_gpu_error() {
        match map_nvml_error(&NvmlError::DriverNotLoaded) {
            AppError::Gpu(message) => assert!(message.contains("драйвер")),
            other => panic!("ожидалась AppError::Gpu, получено: {other:?}"),
        }
    }

    #[test]
    fn detect_gpus_gracefully_handles_missing_nvml() {
        // На машине без NVIDIA должен вернуться Ok(пусто), Err(Gpu) или данные;
        // главное — отсутствие паники.
        match detect_gpus() {
            Ok(_) => {}
            Err(AppError::Gpu(message)) => assert!(!message.is_empty()),
            Err(other) => panic!("неожиданный тип ошибки: {other:?}"),
        }
        assert!(matches!(nvml_available(), Ok(_)));
    }
}
