//! Вкладка «Монитор» (каркас-заглушка).

use ratatui::layout::Rect;
use ratatui::Frame;

use crate::gpu::GpuInfo;
use crate::supervisor::InstanceSnapshot;
use crate::ui::widgets::draw_placeholder;

/// Отрисовать экран вкладки «Монитор».
pub fn draw(frame: &mut Frame, area: Rect, gpus: &[GpuInfo], instances: &[InstanceSnapshot]) {
    let mut lines = vec![
        "Мониторинг GPU, инстансов, моделей и логов (каркас).".to_string(),
        String::new(),
    ];
    if gpus.is_empty() {
        lines.push("GPU: данные не обнаружены (заглушка).".to_string());
    } else {
        for gpu in gpus {
            lines.push(format!(
                "GPU {} {}: VRAM {}/{} МиБ, {}°C, {}%",
                gpu.index,
                gpu.name,
                gpu.used_vram_mb,
                gpu.total_vram_mb,
                gpu.temperature_c.unwrap_or(0),
                gpu.utilization_percent.unwrap_or(0)
            ));
        }
    }
    if instances.is_empty() {
        lines.push("Инстансы: нет данных.".to_string());
    } else {
        for instance in instances {
            lines.push(format!(
                "{} — {}{}",
                instance.profile_name,
                instance.status.label(),
                instance
                    .pid
                    .map(|pid| format!(" (PID {pid})"))
                    .unwrap_or_default()
            ));
        }
    }
    draw_placeholder(frame, area, "Монитор", &lines);
}
