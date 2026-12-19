# Ollama Instance Manager (`oim`)

[![Rust](https://shields.io)](https://rust-lang.org)
[![Platform](https://shields.io)](https://kernel.org)
[![TUI](https://shields.io)](https://ratatui.rs)
[![License: MIT](https://shields.io)](LICENSE)

🌐 **English** | [Русский](README.ru.md)

A lightweight, native terminal user interface (TUI) for Linux to run, isolate, and monitor multiple independent **Ollama** instances across different GPUs—without `systemd` units, Docker containers, or manual terminal juggling.

Built in Rust with `ratatui` and NVML, `oim` gives you `htop`/`btop`-style real-time VRAM, GPU, and RAM telemetry alongside declarative TOML instance profiles, shared model storage, and full mouse + keyboard control.

---

## Why `oim`?

When running local AI coding agents (such as **Hermes Agent**, **Cline**, or **OpenCode**) on a multi-GPU workstation with asymmetric cards (e.g., an RTX 5070 12 GB + RTX 3050 8 GB), letting Ollama automatically split a single model across both cards often bottlenecks inference speed on the slower GPU and PCIe bus.

`oim` solves this by letting you run **dedicated, isolated Ollama servers per GPU**:
- **Primary GPU (`127.0.0.1:11434`):** Main reasoning/coding model with custom `OLLAMA_CONTEXT_LENGTH`, `OLLAMA_FLASH_ATTENTION`, and `OLLAMA_KV_CACHE_TYPE`.
- **Secondary GPU (`127.0.0.1:11435`):** Fast lightweight model for subagents, context compaction, embeddings, or IDE autocomplete—all sharing a single `OLLAMA_MODELS` directory on disk with zero duplication.

---

## Features

- **System Diagnostics (`1: System`):** Live NVIDIA GPU detection via NVML (VRAM usage, utilization, temperature), system RAM stats, `ollama` binary & version check, port availability across all profiles, and `OLLAMA_MODELS` disk usage.
- **Declarative Instance Profiles (`2: Profiles`):** Manage multiple TOML profiles with per-instance `CUDA_VISIBLE_DEVICES`, host/port, shared `OLLAMA_MODELS` path, `OLLAMA_CONTEXT_LENGTH`, `OLLAMA_KV_CACHE_TYPE`, `OLLAMA_FLASH_ATTENTION`, `OLLAMA_NUM_PARALLEL`, `OLLAMA_KEEP_ALIVE`, and custom CLI flags.
- **Shared Model Catalog (`3: Models`):** View installed models (online via `/api/tags` or offline directly from `manifests/`), check disk space & write permissions, delete models with confirmation, and pull new models with a live streaming progress bar (automatically spinning up a temporary CPU-only instance if no server is running).
- **Live Process & GPU Monitor (`4: Monitor`):** Start, stop (`SIGTERM` → `SIGKILL`), and restart managed `ollama serve` processes, inspect loaded models in VRAM (`/api/ps`), track orphaned PIDs on startup, and scroll through real-time server logs.
- **Bilingual UI (`[EN | RU]`):** Instant runtime language switching via `L` or mouse click, persisted in `config.toml`.
- **SSH & Mouse Friendly:** Works seamlessly over SSH and supports both `htop`-style clickable bottom action bars/tabs and full keyboard navigation.

---

## Screenshots

![Monitor](docs/monitor.png)
![Profiles](docs/profiles.png)
![Models](docs/models.png)
![System](docs/system.png)

---

## Requirements

- **OS:** Linux (tested on Arch / CachyOS)
- **NVIDIA Drivers:** `libnvidia-ml.so` (`nvidia-utils`) for GPU telemetry
- **Ollama:** Installed and available in `PATH`
- **Build Dependencies:** Rust toolchain (`rustup`), `git`, `pkgconf`, `openssl`, `base-devel`

---

## Installation

### Build from source

```bash
git clone https://github.com/iroolette/ollama-instance-manager.git
cd ollama-instance-manager
cargo build --release
```

Install both the full binary (`ollama-instance-manager`) and short alias (`oim`) into `~/.local/bin`:

```bash
mkdir -p ~/.local/bin
cp target/release/oim ~/.local/bin/
ln -sf ~/.local/bin/oim ~/.local/bin/ollama-instance-manager
```

Run from anywhere:

```bash
oim
```

*(Note: If the system `ollama.service` is occupying port `11434`, stop it via `sudo systemctl stop ollama` before starting your managed `11434` profile in `oim`.)*

---

## Keybindings

### Global

| Key / Action | Description |
| :--- | :--- |
| `1`–`4` / `F1`–`F4` / `Tab` | Switch between tabs (`System`, `Profiles`, `Models`, `Monitor`) |
| `Mouse Click` | Click tabs, table rows, language toggle `[EN \| RU]`, or bottom action buttons |
| `L` | Toggle interface language (`English` / `Русский`) |
| `q` / `Esc` | Quit application (or close active modal dialog) |

### Tab-Specific

| Tab | Keys | Action |
| :--- | :--- | :--- |
| **2: Profiles** | `↑` / `↓`, `n`, `e` / `Enter`, `d` / `Delete` | Select, create, edit, or delete instance profile |
| **3: Models** | `↑` / `↓`, `p`, `d` / `Delete`, `r`, `m` | Select, pull model, delete model, refresh list, or change `OLLAMA_MODELS` path |
| **4: Monitor** | `↑` / `↓`, `s`, `o`, `r`, `PgUp` / `PgDn` | Select instance, start, stop, restart, or scroll server logs |

---

## Configuration & Storage Paths

`oim` follows standard XDG directories on Linux:
- **Config:** `~/.config/ollama-instance-manager/config.toml`
- **Profiles:** `~/.local/share/ollama-instance-manager/profiles.toml`
- **PIDs & Instance Logs:** `~/.local/share/ollama-instance-manager/run/`

---

## License

This project is licensed under the [MIT License](LICENSE).
