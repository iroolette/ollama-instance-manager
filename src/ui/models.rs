//! Вкладка «Модели» (каркас-заглушка).

use ratatui::layout::Rect;
use ratatui::Frame;

use crate::ollama::{ModelInfo, PullProgress};
use crate::ui::widgets::draw_placeholder;

/// Отрисовать экран вкладки «Модели».
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    models: &[ModelInfo],
    pull_progress: Option<&PullProgress>,
) {
    let mut lines = vec![
        "Управление моделями (каркас).".to_string(),
        "Скачивание через /api/pull, удаление с подтверждением, проверка диска.".to_string(),
        String::new(),
    ];
    if models.is_empty() {
        lines.push("Установленные модели не загружены.".to_string());
    } else {
        for model in models {
            lines.push(format!("{} ({} байт)", model.name, model.size));
        }
    }
    if let Some(progress) = pull_progress {
        lines.push(format!(
            "Скачивание {}: {} ({}%)",
            progress.model,
            progress.status,
            progress.percent()
        ));
    }
    draw_placeholder(frame, area, "Модели", &lines);
}
