//! `dictator --headless`: the engine and the controller hotkey, with no
//! windows or tray. For the Steam Deck's Game Mode, where there is no tray
//! and only the game is drawn. Settings come from the same settings.json the
//! app writes, so set things up in Desktop Mode first.
//!
//! Started as a game's Steam launch option it runs that game too, and exits
//! when the game does:
//!
//! ```text
//! /path/to/Dictator.AppImage --headless -- %command%
//! ```
//!
//! It turns on (loads the model) at once, plays the "ready" chime when it can
//! listen, and logs to stderr.

use crate::config::{Config, Settings};
use crate::controller::Controller;
use crate::engine::{Command, Engine, Host, Snapshot, Status};
use crate::sound::{self, Chime};
use std::process::Command as Process;
use std::sync::Mutex;

struct LogHost {
    chimes: bool,
    last: Mutex<Status>,
}

impl Host for LogHost {
    fn update(&self, snapshot: &Snapshot) {
        let mut last = self.last.lock().unwrap();
        if *last == Status::Loading && snapshot.status == Status::Ready && self.chimes {
            sound::play(Chime::Ready);
        }
        *last = snapshot.status;
        if !snapshot.msg.is_empty() {
            eprintln!("dictator: {}", snapshot.msg);
        }
    }

    fn copy_to_clipboard(&self, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("no clipboard in headless mode")
    }

    fn chime(&self, chime: Chime) {
        if self.chimes {
            sound::play(chime);
        }
    }
}

/// Runs until killed, or until `game` (if given) exits. Returns the exit code.
pub fn run(game: &[String]) -> i32 {
    let settings = Settings::load(&Settings::path());
    let host = LogHost { chimes: settings.chimes, last: Mutex::new(Status::Off) };
    let engine = match Engine::spawn(Config::from_settings(&settings), host) {
        Ok(engine) => Some(engine),
        Err(e) => {
            eprintln!("dictator: can't start: {e:#}");
            None
        }
    };
    if let Some(engine) = &engine {
        engine.send(Command::On);
        let commands = engine.clone();
        let controller = Controller::start(move |c| commands.send(c), |_| {});
        controller.set_binding(&settings.controller_buttons, settings.controller_mode);
        if settings.controller_buttons.is_empty() {
            eprintln!("dictator: no controller button set. Pick one in Dictator's settings, under Controller");
        }
        // Keep the controller thread's handle alive for the whole run.
        std::mem::forget(controller);
    }

    let Some((program, args)) = game.split_first() else {
        loop {
            std::thread::park();
        }
    };
    let mut child = Process::new(program);
    child.args(args);
    clean_env(&mut child);
    match child.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("dictator: can't start {program}: {e}");
            127
        }
    }
}

/// Undoes what the AppImage runtime did to the environment, so the game
/// doesn't inherit Dictator's bundled libraries and GTK settings.
fn clean_env(child: &mut Process) {
    let Some(appdir) = std::env::var_os("APPDIR").map(|d| d.to_string_lossy().into_owned()) else {
        return;
    };
    for key in ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "GDK_BACKEND"] {
        child.env_remove(key);
    }
    for (key, value) in std::env::vars() {
        if !value.contains(&appdir) {
            continue;
        }
        let kept: Vec<&str> = value.split(':').filter(|p| !p.is_empty() && !p.starts_with(&appdir)).collect();
        if kept.is_empty() {
            child.env_remove(&key);
        } else {
            child.env(&key, kept.join(":"));
        }
    }
}
