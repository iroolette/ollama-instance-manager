//! Вкладка «Профили» (каркас-заглушка).

use ratatui::layout::Rect;
use ratatui::Frame;

use crate::supervisor::InstanceSnapshot;
use crate::ui::widgets::draw_placeholder;

/// Отрисовать экран вкладки «Профили».
pub fn draw(frame: &mut Frame, area: Rect, instances: &[InstanceSnapshot]) {
    let mut lines = vec![
        "Управление профилями инстансов (каркас).".to_string(),
        "Поля: GPU, порт, OLLAMA_HOST, OLLAMA_MODELS, параметры окружения.".to_string(),
        String::new(),
    ];
    if instances.is_empty() {
        lines.push("Инстансы не настроены.".to_string());
    } else {
        for instance in instances {
            lines.push(format!(
                "{} — {}",
                instance.profile_name,
                instance.status.label()
            ));
        }
    }
    draw_placeholder(frame, area, "Профили", &lines);
}
