//! Инициализация и восстановление терминала (raw mode, alternate screen, мышь).

use std::io::{self, Stdout};

use crossterm::cursor::Show;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::error::{AppError, AppResult};

/// Тип терминала ratatui, используемый приложением.
pub type TuiTerminal = Terminal<CrosstermBackend<Stdout>>;

/// Войти в raw-mode, включить alternate screen и захват мыши.
pub fn init() -> AppResult<TuiTerminal> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    if let Err(err) = execute!(stdout, EnterAlternateScreen, EnableMouseCapture) {
        let _ = disable_raw_mode();
        return Err(err.into());
    }
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend).map_err(|err| AppError::Terminal(err.to_string()))?;
    Ok(terminal)
}

/// Восстановить состояние терминала после работы TUI.
pub fn restore(terminal: &mut TuiTerminal) -> AppResult<()> {
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture,
        Show
    )?;
    terminal
        .show_cursor()
        .map_err(|err| AppError::Terminal(err.to_string()))?;
    Ok(())
}

/// Аварийное восстановление терминала из panic-hook (без доступа к Terminal).
pub fn emergency_restore() {
    let _ = disable_raw_mode();
    let mut stdout = io::stdout();
    let _ = execute!(stdout, LeaveAlternateScreen, DisableMouseCapture, Show);
}
