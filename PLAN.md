# PLAN.md — план разработки `ollama-manager`

## 1. Цель и границы MVP

Локальная Linux TUI-утилита (`ratatui` + `crossterm`) для управления
несколькими независимыми инстансами `ollama serve` на разных NVIDIA GPU.
Работает по SSH, без systemd и графического окружения.

Входит в MVP: определение GPU/RAM/Ollama/портов; профили в TOML (`CUDA_VISIBLE_DEVICES`,
`OLLAMA_HOST`, `OLLAMA_MODELS`, параметры окружения, доп. аргументы); запуск/остановка
дочерних процессов через `SIGTERM`/`SIGKILL`, PID/логи, очистка сирот; список/скачивание
(`/api/pull` с прогрессом)/удаление моделей, свободное место; мониторинг только своих
инстансов (`/api/ps`, NVML, последние строки логов); мышь и горячие клавиши.

Не входит: чат, подбор модели, рекомендации топологии, внешние Ollama-серверы, история
метрик, systemd, бенчмарки, llama.cpp/vLLM/LM Studio, авторизация, удалённый доступ.

## 2. Архитектура и каналы

- `main.rs`: tracing только в файл, загрузка конфига, raw mode + `AlternateScreen` +
  `EnableMouseCapture`, panic-hook с восстановлением терминала, запуск tokio runtime.
- `app.rs`: `App`, `Tab`, `AppMessage`, `UiLayout`; единый `tokio::select!`:
  `EventStream` (клавиатура/мышь/resize) + тик UI + `mpsc::UnboundedReceiver<AppMessage>`.
  Отправка из фоновых задач — через `mpsc::UnboundedSender<AppMessage>`.
- `ui/*`: только отрисовка по `&App`; возвращает `UiLayout` с `Rect` вкладок и нижних
  кнопок. Клик в `App::on_mouse` → `UiLayout::hit` → `CommandButton` → действие.
- Каналы: `GpuUpdated`, `InstancesUpdated`, `ModelsUpdated`, `PullProgress`,
  `InstanceLog`, `Error`. Фоновые задачи не мутируют `App` напрямую.

### Карта модулей

| Модуль | Ответственность |
|---|---|
| `config.rs` | `AppConfig`, пути `directories`, загрузка/сохранение TOML |
| `error.rs` | `AppError` (thiserror), `AppResult<T>` |
| `gpu.rs` | `GpuInfo`, обнаружение GPU и метрик через NVML |
| `ollama.rs` | `OllamaClient`: version, tags, ps, pull; `LoadedModel`, `ModelInfo`, `PullProgress` |
| `profiles.rs` | `InstanceProfile`, `KvCacheType`, `ProfileStore`, валидация, env |
| `supervisor.rs` | `ServerStatus`, `ManagedInstance`, `InstanceSnapshot`, `Supervisor` |
| `models.rs` | `ModelManager`, `DiskSpace`: список, pull, delete, место на диске |
| `monitor.rs` | фоновая задача периодического опроса GPU/инстансов |
| `app.rs` | состояние, события, цикл `select!`, каналы |
| `ui/` | `setup` (терминал), `widgets` (вкладки/команды/`UiLayout`), экраны вкладок |

## 3. Этапы реализации

На каждом этапе менять **только** перечисленные файлы; новые зависимости добавляются
в `Cargo.toml` только если этап это прямо требует. После этапа: `cargo check`,
`cargo test`, атомарный git-коммит.

### Этап 0. Каркас (выполнен)

- Назначение: компилируемый TUI-скелет, 4 вкладки, мышь, `1-4`/`F1-F4`/`Tab`, `q`/`Esc`.
- Входы/выходы: `AppConfig` по умолчанию → пустое состояние `App`; отрисовка → `UiLayout`.
- Зависимости: `ratatui`, `crossterm`, `tokio`, `futures`, `serde`, `toml`, `tracing`.
- Файлы: `Cargo.toml`, `src/main.rs`, `src/app.rs`, `src/config.rs`, `src/error.rs`,
  `src/gpu.rs`, `src/ollama.rs`, `src/profiles.rs`, `src/supervisor.rs`, `src/models.rs`,
  `src/monitor.rs`, `src/ui/{mod,setup,widgets,profiles,models,monitor}.rs`,
  `README.md`, `PLAN.md`, `AGENTS.md`, `.gitignore`.
- Готовность: `cargo check` и `cargo test` без предупреждений; `cargo run` рисует 4 вкладки.

### Этап 1. Конфигурация и логирование

- Назначение: чтение/сохранение `config.toml`, создание каталогов, стабильный лог-файл.
- Входы: `ProjectDirs`/переменные окружения; выходы: `AppConfig`, файл логов.
- Зависимости: `directories`, `serde`, `toml`, `tracing-subscriber`.
- Файлы (только): `src/config.rs`, `src/main.rs`, `src/error.rs`.
- Готовность: тесты round-trip TOML и путей; `cargo test` проходит.

### Этап 2. GPU (NVML)

- Назначение: список GPU, VRAM total/used/free, температура, загрузка ядра; вывод метрик,
  шкалы VRAM и причины недоступности NVML на вкладке «Система».
- Входы: NVML; выходы: `Vec<GpuInfo>`, `AppMessage::GpuUpdated/GpuError`.
- Зависимости: `nvml-wrapper`.
- Файлы (только): `src/gpu.rs`, `src/app.rs`, `src/monitor.rs`, `src/ui/mod.rs`.
- Готовность: при отсутствии NVML — понятная ошибка без паники; unit-тесты парсинга,
  ошибок и шкалы VRAM; `cargo check`.

### Этап 3. Профили

- Назначение: `InstanceProfile`, `validate`, `env_vars`, хранение `ProfileStore` в TOML.
- Входы: TOML-файл; выходы: профили + env/аргументы для `ollama serve`.
- Зависимости: `serde`, `toml`, `src/error.rs`.
- Файлы (только): `src/profiles.rs`.
- Готовность: тесты валидации, env-переменных, load/save round-trip; `cargo test`.

### Этап 4. HTTP-клиент Ollama

- Назначение: `version`, `tags`, `ps`, потоковый `pull` в `PullProgress`.
- Входы: `host:port`, HTTP ответы Ollama; выходы: `ModelInfo`, `LoadedModel`, `PullProgress`.
- Зависимости: `reqwest`, `serde_json`, `tokio::sync::mpsc`.
- Файлы (только): `src/ollama.rs`.
- Готовность: разбор NDJSON pull и ошибок HTTP; тесты на фикстурах/локальном сервере;
  `cargo test`.

### Этап 5. Супервизор процессов

- Назначение: старт `ollama serve` (`tokio::process`), ожидание `/api/version`, PID/логи,
  `SIGTERM` → `SIGKILL` (`nix`), очистка сирот, проверка занятого порта/бинарника.
- Входы: `InstanceProfile`, `AppConfig`, `OllamaClient`; выходы: `ManagedInstance`,
  `InstanceSnapshot`, строки логов в канал.
- Зависимости: `tokio::process`, `nix`, `tracing`.
- Файлы (только): `src/supervisor.rs`.
- Готовность: тесты статусов и остановки дочернего `sleep`; `cargo check`/`cargo test`.

### Этап 6. Модели и диск

- Назначение: список установленных моделей, скачивание через `/api/pull` (при необходимости
  временный CPU-only инстанс), удаление, проверка свободного места (`statvfs`).
- Входы: `models_dir`, `OllamaClient`, `PullProgress`; выходы: `Vec<ModelInfo>`, `DiskSpace`.
- Зависимости: `ollama`, `models`, `nix::sys::statvfs`, `tokio`.
- Файлы (только): `src/models.rs`.
- Готовность: тесты расчёта места и ошибок; `cargo test`.

### Этап 7. Мониторинг

- Назначение: периодический опрос GPU и инстансов, отправка сообщений в `App`.
- Входы: `AppConfig`, `Supervisor`/снимки, `OllamaClient`; выходы: `AppMessage`.
- Зависимости: `tokio`, `gpu`, `ollama`, `supervisor`, `app::AppMessage`.
- Файлы (только): `src/monitor.rs`.
- Готовность: отсутствие блокировки runtime (NVML в `spawn_blocking`), backpressure через
  `try_send`/ограничение буфера; `cargo check`.

### Этап 8. Экраны TUI

- Назначение: реальные экраны «Система» (GPU/RAM/Ollama/порты), «Профили» (редактор),
  «Модели» (прогресс-бар, подтверждение удаления), «Монитор» (статусы, `/api/ps`, логи).
- Входы: `&App`; выходы: только `UiLayout` и отрисовка; без бизнес-логики.
- Зависимости: `ratatui`, типы `app`, `gpu`, `ollama`, `supervisor`.
- Файлы (только): `src/ui/{mod,widgets,profiles,models,monitor}.rs`.
- Готовность: `cargo check`, тесты `UiLayout`; ручная проверка кликов/клавиш.

### Этап 9. Интеграция действий

- Назначение: связать экраны и кнопки/хоткеи с `Supervisor`/`ModelManager`, фоновыми
  задачами, подтверждениями и сообщениями об ошибках; очистка сирот при старте.
- Входы: события UI; выходы: `tokio::spawn` задач, `AppMessage`.
- Зависимости: все модули.
- Файлы (только): `src/app.rs`, `src/main.rs`, `src/ui/setup.rs`.
- Готовность: полный сценарий MVP вручную, `cargo check`, `cargo test`, восстановление
  терминала при выходе/панике.

## 4. Риски и снижение

- **Нет NVML/доступа к GPU**: показывать пустой список и причину, не падать; скрывать
  GPU-поля только в UI.
- **Логи ломают TUI**: tracing пишет в `SharedLogFile`, stdout/stderr не используются во
  время raw mode; panic-hook восстанавливает терминал до вывода паники.
- **Осиротевшие процессы/PID reuse**: PID-файл + проверка командной строки процесса;
  очистка только своих процессов при старте.
- **Занятый порт/нет `ollama`**: проверка до spawn, статус `Error`, понятное сообщение.
- **Блокировка async runtime**: NVML/statvfs через `spawn_blocking`, процессы через
  `tokio::process`; `MissedTickBehavior::Skip`.
- **Смешение ответственности**: UI не вызывает модули напрямую; только `App` и каналы.
- **Рост памяти логов**: кольцевой буфер последних N строк на профиль (сейчас 500).
- **Одновременный pull в общую `OLLAMA_MODELS`**: один активный pull, блокировка/проверка
  свободного места до старта.
