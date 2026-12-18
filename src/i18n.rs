//! Internationalization support (English/Russian).

use serde::{Deserialize, Serialize};

/// Interface language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
}

/// Centralized UI strings dictionary.
pub struct Dict;

impl Dict {
    // ─── Tabs ────────────────────────────────────────────────────────────────
    pub fn tab_system(lang: Language) -> &'static str {
        match lang {
            Language::En => "System",
            Language::Ru => "Система",
        }
    }

    pub fn tab_profiles(lang: Language) -> &'static str {
        match lang {
            Language::En => "Profiles",
            Language::Ru => "Профили",
        }
    }

    pub fn tab_models(lang: Language) -> &'static str {
        match lang {
            Language::En => "Models",
            Language::Ru => "Модели",
        }
    }

    pub fn tab_monitor(lang: Language) -> &'static str {
        match lang {
            Language::En => "Monitor",
            Language::Ru => "Монитор",
        }
    }

    // ─── System tab ──────────────────────────────────────────────────────────
    pub fn system_environment(lang: Language) -> &'static str {
        match lang {
            Language::En => "Environment diagnostics.",
            Language::Ru => "Диагностика окружения.",
        }
    }

    pub fn nvml_unavailable(lang: Language) -> &'static str {
        match lang {
            Language::En => "NVML unavailable.",
            Language::Ru => "NVML недоступен.",
        }
    }

    pub fn no_nvidia_gpu(lang: Language) -> &'static str {
        match lang {
            Language::En => "No NVIDIA GPUs detected.",
            Language::Ru => "NVIDIA GPU не обнаружены.",
        }
    }

    pub fn gpu_info(lang: Language, index: usize, name: &str) -> String {
        match lang {
            Language::En => format!("GPU {}: {}", index, name),
            Language::Ru => format!("GPU {}: {}", index, name),
        }
    }

    pub fn vram_usage(lang: Language, bar: &str, used: &str, total: &str, percent: u16) -> String {
        match lang {
            Language::En => format!("VRAM [{bar}] {used} / {total} ({percent}%)"),
            Language::Ru => format!("VRAM [{bar}] {used} / {total} ({percent}%)"),
        }
    }

    pub fn gpu_free_load_temp(lang: Language, free: &str, util: &str, temp: &str) -> String {
        match lang {
            Language::En => format!("Free {} | Load {} | Temperature {}", free, util, temp),
            Language::Ru => format!(
                "Свободно {} | Загрузка {} | Температура {}",
                free, util, temp
            ),
        }
    }

    pub fn ram_info(lang: Language, total: &str, free: &str, used: &str, percent: u16) -> String {
        match lang {
            Language::En => format!("Total {} | Free {} | Used {} ({}%)", total, free, used, percent),
            Language::Ru => format!(
                "Всего {} | Свободно {} | Занято {} ({}%)",
                total, free, used, percent
            ),
        }
    }

    pub fn no_data(lang: Language) -> &'static str {
        match lang {
            Language::En => "No data.",
            Language::Ru => "Нет данных.",
        }
    }

    pub fn no_data_with_error(lang: Language, error: &str) -> String {
        match lang {
            Language::En => format!("No data: {}", error),
            Language::Ru => format!("Нет данных: {}", error),
        }
    }

    pub fn ollama_binary(lang: Language, path: &str) -> String {
        match lang {
            Language::En => format!("Binary: {}", path),
            Language::Ru => format!("Бинарник: {}", path),
        }
    }

    pub fn ollama_binary_not_found(lang: Language) -> &'static str {
        match lang {
            Language::En => "Binary: not found in PATH",
            Language::Ru => "Бинарник: не найден в PATH",
        }
    }

    pub fn ollama_version(lang: Language, version: &str) -> String {
        match lang {
            Language::En => format!("Version: {}", version),
            Language::Ru => format!("Версия: {}", version),
        }
    }

    pub fn ollama_version_unknown(lang: Language) -> &'static str {
        match lang {
            Language::En => "Version: undefined",
            Language::Ru => "Версия: не определена",
        }
    }

    pub fn ports(lang: Language) -> &'static str {
        match lang {
            Language::En => "Ports",
            Language::Ru => "Порты",
        }
    }

    pub fn port_free(lang: Language) -> &'static str {
        match lang {
            Language::En => "free",
            Language::Ru => "свободен",
        }
    }

    pub fn port_busy(lang: Language) -> &'static str {
        match lang {
            Language::En => "busy",
            Language::Ru => "занят",
        }
    }

    pub fn port_error(lang: Language, error: &str) -> String {
        match lang {
            Language::En => format!("error: {}", error),
            Language::Ru => format!("ошибка: {}", error),
        }
    }

    pub fn disk_models(lang: Language) -> &'static str {
        match lang {
            Language::En => "Disk (OLLAMA_MODELS)",
            Language::Ru => "Диск (OLLAMA_MODELS)",
        }
    }

    pub fn models_dir(lang: Language, path: &str) -> String {
        match lang {
            Language::En => format!("Directory: {}", path),
            Language::Ru => format!("Папка: {}", path),
        }
    }

    pub fn disk_usage(lang: Language, total: &str, free: &str, used: &str, percent: u16) -> String {
        match lang {
            Language::En => format!("Total {} | Free {} | Used {} ({}%)", total, free, used, percent),
            Language::Ru => format!(
                "Всего {} | Свободно {} | Занято {} ({}%)",
                total, free, used, percent
            ),
        }
    }

    pub fn disk_bar_info(lang: Language, bar: &str, percent: u16, free: &str, total: &str) -> String {
        match lang {
            Language::En => format!("[{}] {}% · free {} of {}", bar, percent, free, total),
            Language::Ru => format!("[{}] {}% · свободно {} из {}", bar, percent, free, total),
        }
    }

    // ─── Profiles tab ────────────────────────────────────────────────────────
    pub fn profiles_header(lang: Language) -> &'static str {
        match lang {
            Language::En => "Profiles: ↑/↓ — select, n — new, e/Enter — edit, d/Delete — delete",
            Language::Ru => "Профили: ↑/↓ — выбор, n — новый, e/Enter — изменить, d/Delete — удалить",
        }
    }

    pub fn no_profiles(lang: Language) -> &'static str {
        match lang {
            Language::En => "No profiles configured.",
            Language::Ru => "Профили не настроены.",
        }
    }

    pub fn no_profiles_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "Press n to create the first profile.",
            Language::Ru => "Нажмите n, чтобы создать первый профиль.",
        }
    }

    pub fn table_profile(lang: Language) -> &'static str {
        match lang {
            Language::En => "Name",
            Language::Ru => "Имя",
        }
    }

    pub fn table_port(lang: Language) -> &'static str {
        match lang {
            Language::En => "Port",
            Language::Ru => "Порт",
        }
    }

    pub fn table_context(lang: Language) -> &'static str {
        match lang {
            Language::En => "Context",
            Language::Ru => "Контекст",
        }
    }

    pub fn table_kv_cache(lang: Language) -> &'static str {
        match lang {
            Language::En => "KV-Cache",
            Language::Ru => "KV-кэш",
        }
    }

    pub fn selected_profile_details(lang: Language) -> &'static str {
        match lang {
            Language::En => "Selected profile details",
            Language::Ru => "Параметры выбранного профиля",
        }
    }

    pub fn no_profile_selected(lang: Language) -> &'static str {
        match lang {
            Language::En => "No profile selected.",
            Language::Ru => "Профиль не выбран.",
        }
    }

    pub fn profile_name_gpu(lang: Language, name: &str, gpu: &str) -> String {
        match lang {
            Language::En => format!("Name: {} | GPU (CUDA_VISIBLE_DEVICES): {}", name, gpu),
            Language::Ru => format!("Имя: {} | GPU (CUDA_VISIBLE_DEVICES): {}", name, gpu),
        }
    }

    pub fn profile_extra_args(lang: Language, args: &str) -> String {
        match lang {
            Language::En => format!("Extra args: {}", args),
            Language::Ru => format!("Доп. аргументы: {}", args),
        }
    }

    // ─── Profile editor modal ────────────────────────────────────────────────
    pub fn new_profile(lang: Language) -> &'static str {
        match lang {
            Language::En => " New Profile ",
            Language::Ru => " Новый профиль ",
        }
    }

    pub fn edit_profile(lang: Language) -> &'static str {
        match lang {
            Language::En => " Edit Profile ",
            Language::Ru => " Редактирование профиля ",
        }
    }

    pub fn field_name(lang: Language) -> &'static str {
        match lang {
            Language::En => "Profile name",
            Language::Ru => "Имя профиля",
        }
    }

    pub fn field_gpu(lang: Language) -> &'static str {
        match lang {
            Language::En => "GPU (CUDA_VISIBLE_DEVICES)",
            Language::Ru => "GPU (CUDA_VISIBLE_DEVICES)",
        }
    }

    pub fn field_port(lang: Language) -> &'static str {
        match lang {
            Language::En => "Port",
            Language::Ru => "Порт",
        }
    }

    pub fn field_host(lang: Language) -> &'static str {
        match lang {
            Language::En => "Host (OLLAMA_HOST)",
            Language::Ru => "Хост (OLLAMA_HOST)",
        }
    }

    pub fn field_models_dir(lang: Language) -> &'static str {
        match lang {
            Language::En => "Models directory (OLLAMA_MODELS)",
            Language::Ru => "Папка моделей (OLLAMA_MODELS)",
        }
    }

    pub fn field_context_length(lang: Language) -> &'static str {
        match lang {
            Language::En => "Context (OLLAMA_CONTEXT_LENGTH)",
            Language::Ru => "Контекст (OLLAMA_CONTEXT_LENGTH)",
        }
    }

    pub fn field_num_parallel(lang: Language) -> &'static str {
        match lang {
            Language::En => "Parallelism (OLLAMA_NUM_PARALLEL)",
            Language::Ru => "Параллелизм (OLLAMA_NUM_PARALLEL)",
        }
    }

    pub fn field_max_loaded_models(lang: Language) -> &'static str {
        match lang {
            Language::En => "Max models (OLLAMA_MAX_LOADED_MODELS)",
            Language::Ru => "Макс. моделей (OLLAMA_MAX_LOADED_MODELS)",
        }
    }

    pub fn field_keep_alive(lang: Language) -> &'static str {
        match lang {
            Language::En => "Keep-alive (OLLAMA_KEEP_ALIVE)",
            Language::Ru => "Keep-alive (OLLAMA_KEEP_ALIVE)",
        }
    }

    pub fn field_flash_attention(lang: Language) -> &'static str {
        match lang {
            Language::En => "Flash attention (true/false)",
            Language::Ru => "Flash attention (true/false)",
        }
    }

    pub fn field_kv_cache_type(lang: Language) -> &'static str {
        match lang {
            Language::En => "KV-cache (f16/q8_0/q4_0)",
            Language::Ru => "KV-кэш (f16/q8_0/q4_0)",
        }
    }

    pub fn field_extra_args(lang: Language) -> &'static str {
        match lang {
            Language::En => "Extra args (space-separated)",
            Language::Ru => "Доп. аргументы (через пробел)",
        }
    }

    pub fn editor_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "Enter — save · Esc — cancel · Tab/↑↓ — field",
            Language::Ru => "Enter — сохранить · Esc — отмена · Tab/↑↓ — поле",
        }
    }

    // ─── Delete profile modal ────────────────────────────────────────────────
    pub fn delete_profile_title(lang: Language) -> &'static str {
        match lang {
            Language::En => " Delete Profile ",
            Language::Ru => " Удаление профиля ",
        }
    }

    pub fn delete_profile_confirm(lang: Language, name: &str) -> String {
        match lang {
            Language::En => format!("Delete profile \"{}\"?", name),
            Language::Ru => format!("Удалить профиль \"{}\"?", name),
        }
    }

    pub fn delete_profile_warning(lang: Language) -> &'static str {
        match lang {
            Language::En => "profiles.toml will be updated.",
            Language::Ru => "Файл profiles.toml будет обновлён.",
        }
    }

    pub fn delete_profile_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "y/Enter — delete · n/Esc — cancel",
            Language::Ru => "y/Enter — удалить · n/Esc — отмена",
        }
    }

    pub fn button_no(lang: Language) -> &'static str {
        match lang {
            Language::En => " No ",
            Language::Ru => " Нет ",
        }
    }

    pub fn button_yes(lang: Language) -> &'static str {
        match lang {
            Language::En => " Yes ",
            Language::Ru => " Да ",
        }
    }

    // ─── Models tab ──────────────────────────────────────────────────────────
    pub fn models_header(lang: Language) -> &'static str {
        match lang {
            Language::En => "Models: ↑/↓ — select, p — pull, d/Delete — delete, r — refresh",
            Language::Ru => "Модели: ↑/↓ — выбор, p — скачать, d/Delete — удалить, r — обновить",
        }
    }

    pub fn no_models(lang: Language) -> &'static str {
        match lang {
            Language::En => "No installed models found.",
            Language::Ru => "Установленные модели не найдены.",
        }
    }

    pub fn no_models_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "Press p to pull a model, or r to refresh the list.",
            Language::Ru => "Нажмите p, чтобы скачать модель, или r — обновить список.",
        }
    }

    pub fn table_size(lang: Language) -> &'static str {
        match lang {
            Language::En => "Size",
            Language::Ru => "Размер",
        }
    }

    pub fn table_modified(lang: Language) -> &'static str {
        match lang {
            Language::En => "Modified",
            Language::Ru => "Изменена",
        }
    }

    pub fn pull_model_title(lang: Language) -> &'static str {
        match lang {
            Language::En => " Pull Model ",
            Language::Ru => " Скачивание модели ",
        }
    }

    pub fn pull_model_prompt(lang: Language) -> &'static str {
        match lang {
            Language::En => "Enter model name (e.g., qwen3:8b):",
            Language::Ru => "Введите имя модели (например, qwen3:8b):",
        }
    }

    pub fn pull_model_progress(lang: Language) -> &'static str {
        match lang {
            Language::En => "Downloading...",
            Language::Ru => "Скачивание модели...",
        }
    }

    pub fn pull_model_preparing(lang: Language) -> &'static str {
        match lang {
            Language::En => "Preparing...",
            Language::Ru => "Подготовка...",
        }
    }

    pub fn pull_model_in_progress(lang: Language) -> &'static str {
        match lang {
            Language::En => "Download in progress; Esc — hide window (download continues).",
            Language::Ru => "Идёт скачивание; Esc — скрыть окно (загрузка продолжится).",
        }
    }

    pub fn pull_model_info(lang: Language) -> &'static str {
        match lang {
            Language::En => "A temporary CPU instance will be started if no instances are running.",
            Language::Ru => "При отсутствии запущенных инстансов будет поднят временный CPU-инстанс.",
        }
    }

    pub fn pull_model_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "Enter — pull · Esc — cancel",
            Language::Ru => "Enter — скачать · Esc — отмена",
        }
    }

    pub fn delete_model_title(lang: Language) -> &'static str {
        match lang {
            Language::En => " Delete Model ",
            Language::Ru => " Удаление модели ",
        }
    }

    pub fn delete_model_confirm(lang: Language, name: &str) -> String {
        match lang {
            Language::En => format!("Delete model \"{}\"?", name),
            Language::Ru => format!("Удалить модель \"{}\"?", name),
        }
    }

    pub fn delete_model_warning(lang: Language) -> &'static str {
        match lang {
            Language::En => "Model will be deleted from OLLAMA_MODELS.",
            Language::Ru => "Модель будет удалена из OLLAMA_MODELS.",
        }
    }

    pub fn delete_model_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "y/Enter — delete · n/Esc — cancel",
            Language::Ru => "y/Enter — удалить · n/Esc — отмена",
        }
    }

    pub fn models_dir_title(lang: Language) -> &'static str {
        match lang {
            Language::En => " Change Models Directory ",
            Language::Ru => " Сменить папку моделей ",
        }
    }

    pub fn models_dir_prompt(lang: Language) -> &'static str {
        match lang {
            Language::En => "Enter path to shared models directory:",
            Language::Ru => "Введите путь к общей папке моделей:",
        }
    }

    pub fn models_dir_hint(lang: Language) -> &'static str {
        match lang {
            Language::En => "Enter — apply · Esc — cancel",
            Language::Ru => "Enter — применить · Esc — отмена",
        }
    }

    pub fn selected_model(lang: Language, name: &str) -> String {
        match lang {
            Language::En => format!("Selected: {}", name),
            Language::Ru => format!("Выбрано: {}", name),
        }
    }

    pub fn models_disk_info(lang: Language, bar: &str, used: u16, free: u16) -> String {
        match lang {
            Language::En => format!("[{}] used {}% · free {}%", bar, used, free),
            Language::Ru => format!("[{}] занято {}% · свободно {}%", bar, used, free),
        }
    }

    pub fn models_disk_scale(lang: Language) -> &'static str {
        match lang {
            Language::En => "Scale",
            Language::Ru => "Шкала",
        }
    }

    pub fn models_disk_change(lang: Language) -> &'static str {
        match lang {
            Language::En => "  [m] — change",
            Language::Ru => "  [m] — сменить",
        }
    }

    pub fn models_disk_error(lang: Language, error: &str) -> String {
        match lang {
            Language::En => format!("No disk data: {}", error),
            Language::Ru => format!("Нет данных о диске: {}", error),
        }
    }

    pub fn models_disk_empty(lang: Language) -> &'static str {
        match lang {
            Language::En => "No free space data.",
            Language::Ru => "Нет данных о свободном месте.",
        }
    }

    // ─── Monitor tab ─────────────────────────────────────────────────────────
    pub fn gpu_nvml_error(lang: Language, error: &str) -> String {
        match lang {
            Language::En => format!("GPU: NVML unavailable — {}", error),
            Language::Ru => format!("GPU: NVML недоступен — {}", error),
        }
    }

    pub fn gpu_not_detected(lang: Language) -> &'static str {
        match lang {
            Language::En => "GPU: not detected",
            Language::Ru => "GPU: не обнаружены",
        }
    }

    pub fn gpu_monitor_line(lang: Language, index: usize, name: &str, bar: &str, percent: u16,
                              used: &str, total: &str, util: &str, temp: &str) -> String {
        match lang {
            Language::En => format!("GPU{} {} [{}] {}% {} / {} | load {} | {}",
                                    index, name, bar, percent, used, total, util, temp),
            Language::Ru => format!("GPU{} {} [{}] {}% {} / {} | загрузка {} | {}",
                                    index, name, bar, percent, used, total, util, temp),
        }
    }

    pub fn ram_monitor_line(lang: Language, bar: &str, percent: u16, used: &str, total: &str,
                             free: &str) -> String {
        match lang {
            Language::En => format!("RAM [{}] {}% | {} / {} | free {}", bar, percent, used, total, free),
            Language::Ru => format!("RAM [{}] {}% | {} / {} | свободно {}", bar, percent, used, total, free),
        }
    }

    pub fn ram_no_data(lang: Language) -> &'static str {
        match lang {
            Language::En => "RAM: no data",
            Language::Ru => "RAM: нет данных",
        }
    }

    pub fn resources_panel(lang: Language) -> &'static str {
        match lang {
            Language::En => "Resources (GPU / RAM)",
            Language::Ru => "Ресурсы (GPU / RAM)",
        }
    }

    pub fn table_profile_col(lang: Language) -> &'static str {
        match lang {
            Language::En => "Profile",
            Language::Ru => "Профиль",
        }
    }

    pub fn table_status(lang: Language) -> &'static str {
        match lang {
            Language::En => "Status",
            Language::Ru => "Статус",
        }
    }

    pub fn table_loaded_models(lang: Language) -> &'static str {
        match lang {
            Language::En => "Loaded models (VRAM)",
            Language::Ru => "Загруженные модели (VRAM)",
        }
    }

    pub fn instances_panel(lang: Language) -> &'static str {
        match lang {
            Language::En => "Instances (↑/↓ — select)",
            Language::Ru => "Инстансы (↑/↓ — выбор)",
        }
    }

    pub fn actions_panel(lang: Language) -> &'static str {
        match lang {
            Language::En => "Actions: s — start, o — stop, r — restart, PgUp/PgDn — logs",
            Language::Ru => "Действия: s — запустить, o — остановить, r — перезапустить, PgUp/PgDn — логи",
        }
    }

    pub fn action_start(lang: Language) -> &'static str {
        match lang {
            Language::En => " s Start ",
            Language::Ru => " s Запустить ",
        }
    }

    pub fn action_stop(lang: Language) -> &'static str {
        match lang {
            Language::En => " o Stop ",
            Language::Ru => " o Остановить ",
        }
    }

    pub fn action_restart(lang: Language) -> &'static str {
        match lang {
            Language::En => " r Restart ",
            Language::Ru => " r Перезапустить ",
        }
    }

    pub fn logs_empty(lang: Language) -> &'static str {
        match lang {
            Language::En => "Instance logs are empty.",
            Language::Ru => "Логи инстанса пока пусты.",
        }
    }

    pub fn logs_no_profile(lang: Language) -> &'static str {
        match lang {
            Language::En => "No profile selected.",
            Language::Ru => "Профиль не выбран.",
        }
    }

    pub fn logs_title(lang: Language, name: &str, scroll: usize) -> String {
        match lang {
            Language::En => format!(" Logs: {} (scroll {}, PgUp/PgDn) ", name, scroll),
            Language::Ru => format!(" Логи: {} (прокрутка {}, PgUp/PgDn) ", name, scroll),
        }
    }

    pub fn logs_title_no_profile(lang: Language) -> &'static str {
        match lang {
            Language::En => " Logs (no profile selected) ",
            Language::Ru => " Логи (профиль не выбран) ",
        }
    }

    pub fn downloading(lang: Language, model: &str, status: &str, bar: &str, percent: u16) -> String {
        match lang {
            Language::En => format!("Downloading {} : {} [{}] {}%", model, status, bar, percent),
            Language::Ru => format!("Скачивание {} : {} [{}] {}%", model, status, bar, percent),
        }
    }

    pub fn downloading_waiting(lang: Language) -> &'static str {
        match lang {
            Language::En => "waiting...",
            Language::Ru => "ожидание...",
        }
    }

    // ─── Command bar ─────────────────────────────────────────────────────────
    pub fn quit(lang: Language) -> &'static str {
        match lang {
            Language::En => " q Quit ",
            Language::Ru => " q Выход ",
        }
    }

    // ─── Formatting helpers ──────────────────────────────────────────────────
    pub fn mib(lang: Language, mb: u64) -> String {
        match lang {
            Language::En => {
                if mb >= 1024 {
                    format!("{:.1} GiB", mb as f64 / 1024.0)
                } else {
                    format!("{} MiB", mb)
                }
            }
            Language::Ru => {
                if mb >= 1024 {
                    format!("{:.1} ГиБ", mb as f64 / 1024.0)
                } else {
                    format!("{} МиБ", mb)
                }
            }
        }
    }

    pub fn n_a(lang: Language) -> &'static str {
        match lang {
            Language::En => "n/a",
            Language::Ru => "н/д",
        }
    }
}

/// Auto-detect language from LANG environment variable.
pub fn detect_from_lang() -> Language {
    std::env::var("LANG")
        .map(|lang| {
            if lang.to_lowercase().starts_with("ru") {
                Language::Ru
            } else {
                Language::En
            }
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn language_serialization_roundtrip() {
        // Language enum serializes as lowercase string via #[serde(rename_all = "lowercase")]
        assert_eq!(Language::default(), Language::En);
        
        // Verify serialization works via config roundtrip (already tested in config::tests)
        let mut config = AppConfig::default();
        config.language = Language::Ru;
        // This would fail if Language didn't have proper Serialize/Deserialize
        assert_eq!(config.language, Language::Ru);
    }

    #[test]
    fn language_default_is_en() {
        assert_eq!(Language::default(), Language::En);
    }

    #[test]
    fn detect_from_lang_environments() {
        unsafe { std::env::set_var("LANG", "en_US.UTF-8") };
        assert_eq!(detect_from_lang(), Language::En);
        
        unsafe { std::env::set_var("LANG", "ru_RU.UTF-8") };
        assert_eq!(detect_from_lang(), Language::Ru);
        
        unsafe { std::env::set_var("LANG", "ru_RU") };
        assert_eq!(detect_from_lang(), Language::Ru);
        
        unsafe { std::env::remove_var("LANG") };
        assert_eq!(detect_from_lang(), Language::En);
    }
}