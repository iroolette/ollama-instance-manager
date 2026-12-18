# ollama-instance-manager

Локальная терминальная утилита (TUI в стиле `htop`/`btop`) для Linux, которая
управляет несколькими независимыми инстансами Ollama на разных видеокартах NVIDIA.
Работает по SSH, без systemd и графического окружения.

> Текущее состояние — **компилирующийся каркас**: реализованы интерфейсы модулей,
> 4 вкладки, навигация клавиатурой и мышью, безопасный выход с восстановлением
> терминала. Бизнес-логика GPU, процессов, сети и моделей пока является заглушками
> (см. `PLAN.md`).

## Запуск

```bash
cargo run
cargo check
cargo test
cargo build --release
# или после сборки:
# ./target/release/ollama-instance-manager
# ./target/release/oim  (короткая команда)
```

Требования: Linux, Rust (edition 2021), для реального мониторинга GPU — NVIDIA
драйвер с NVML (в каркасе не требуется). Для запуска TUI нужен интерактивный
терминал.

## Горячие клавиши и мышь

| Действие | Клавиши |
|---|---|
| Вкладка «Система» | `1` или `F1` |
| Вкладка «Профили» | `2` или `F2` |
| Вкладка «Модели» | `3` или `F3` |
| Вкладка «Монитор» | `4` или `F4` |
| Следующая вкладка | `Tab` |
| Предыдущая вкладка | `Shift+Tab` |
| Выход | `q` или `Esc` |

Мышь: клик по вкладкам верхней панели или по кнопкам нижней панели команд
(`F1/1 Система`, `F2/2 Профили`, `F3/3 Модели`, `F4/4 Монитор`, `q Выход`).

## Конфигурация и логи

- Конфиг: `~/.config/ollama-instance-manager/config.toml` (создаётся/читается через `directories`).
- Профили: `~/.config/ollama-instance-manager/profiles.toml`.
- Общая папка моделей: `~/.local/share/ollama-instance-manager/models`.
- PID и логи инстансов: `~/.local/share/ollama-instance-manager/run/`.
- Лог утилиты: `~/.config/ollama-instance-manager/ollama-instance-manager.log` — единственный вывод
  `tracing`, в stdout/stderr во время TUI ничего не пишется.

## Структура

```text
src/
  main.rs       запуск, логирование в файл, терминал, panic-hook
  app.rs        состояние, вкладки, UiLayout, цикл tokio::select!
  config.rs     AppConfig, пути, TOML
  error.rs      AppError/AppResult
  gpu.rs        GpuInfo, NVML (заглушка)
  ollama.rs     HTTP-клиент Ollama (заглушка)
  profiles.rs   InstanceProfile, ProfileStore (заглушка хранения)
  supervisor.rs ServerStatus, управление процессами (заглушка)
  models.rs     модели и диск (заглушка)
  monitor.rs    фоновая задача мониторинга
  ui/           отрисовка вкладок, виджеты, setup терминала
```

Подробный порядок реализации и границы файлов по этапам — в `PLAN.md`.
