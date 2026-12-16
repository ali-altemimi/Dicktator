//! Controller hotkey: hold (or press) buttons on a Steam Deck to record.
//!
//! In the Deck's Game Mode, keyboard shortcuts never reach other apps, so
//! Dictator reads the controller itself, straight from its HID device, next to
//! Steam. Steam keeps working as normal and still sends the button's own
//! binding to the game (set it to nothing in the Steam layout if you don't want
//! that). Steam's udev rules let the logged-in user read the device.
//!
//! Only one Dictator process reads the controller at a time (a lock file), so
//! the app and a `--headless` copy started with the game don't both react.

use crate::config::HotkeyMode;
use crate::engine::Command;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// Button names, and where each sits in the Deck's input report (byte, bit).
/// The layout is the one Linux's hid-steam driver reads. Steam and Quick
/// Access are left out: Steam uses them itself.
pub const BUTTONS: &[(&str, usize, u8)] = &[
    ("A", 8, 7),
    ("B", 8, 5),
    ("X", 8, 6),
    ("Y", 8, 4),
    ("L1", 8, 3),
    ("R1", 8, 2),
    ("L2", 8, 1),
    ("R2", 8, 0),
    ("L3", 10, 6),
    ("R3", 11, 2),
    ("L4", 13, 1),
    ("R4", 13, 2),
    ("L5", 9, 7),
    ("R5", 10, 0),
    ("Up", 9, 0),
    ("Down", 9, 3),
    ("Left", 9, 2),
    ("Right", 9, 1),
    ("View", 9, 4),
    ("Menu", 9, 6),
    ("Left pad", 10, 1),
    ("Right pad", 10, 2),
];

/// A set of buttons, one bit per entry in [`BUTTONS`].
type Buttons = u32;

/// The held buttons in a Steam Deck input report, or None if it isn't one.
fn parse_deck_report(report: &[u8]) -> Option<Buttons> {
    // Header: 0x01 0x00, then the report type (0x09 = Deck state), then length.
    if report.len() < 16 || report[0] != 0x01 || report[1] != 0x00 || report[2] != 0x09 {
        return None;
    }
    Some(BUTTONS.iter().enumerate().fold(0, |held, (i, &(_, byte, bit))| {
        if report[byte] & (1 << bit) != 0 { held | 1 << i } else { held }
    }))
}

fn mask(names: &[String]) -> Buttons {
    names
        .iter()
        .filter_map(|n| BUTTONS.iter().position(|(b, _, _)| b == n))
        .fold(0, |m, i| m | 1 << i)
}

fn names(held: Buttons) -> Vec<&'static str> {
    BUTTONS.iter().enumerate().filter(|(i, _)| held & 1 << i != 0).map(|(_, b)| b.0).collect()
}

/// Turns button changes into engine commands. The binding fires when all its
/// buttons are down (other buttons may be down too).
#[derive(Debug)]
struct Binding {
    mask: Buttons,
    mode: HotkeyMode,
    active: bool,
}

impl Binding {
    fn update(&mut self, held: Buttons) -> Option<Command> {
        let active = self.mask != 0 && held & self.mask == self.mask;
        if active == self.active {
            return None;
        }
        self.active = active;
        match (self.mode, active) {
            (HotkeyMode::Hold, true) => Some(Command::Start),
            (HotkeyMode::Hold, false) => Some(Command::Stop),
            (HotkeyMode::Toggle, true) => Some(Command::Toggle),
            (HotkeyMode::Toggle, false) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// No controller support on this system yet.
    Unsupported,
    /// No Steam Deck controller found (or no permission to read it).
    Missing,
    /// Another Dictator (the app, or one started with a game) has it.
    Busy,
    Connected,
}

struct Inner {
    binding: Binding,
    /// The settings window wants to see every button press.
    listening: bool,
    state: State,
}

/// Handle to the controller thread.
#[derive(Clone)]
pub struct Controller {
    inner: Arc<Mutex<Inner>>,
}

impl Controller {
    /// Starts watching the controller. `on_command` gets recording commands;
    /// `on_buttons` gets the held buttons on every change while listening.
    pub fn start(
        on_command: impl Fn(Command) + Send + 'static,
        on_buttons: impl Fn(Vec<&'static str>) + Send + 'static,
    ) -> Self {
        let inner = Arc::new(Mutex::new(Inner {
            binding: Binding { mask: 0, mode: HotkeyMode::Hold, active: false },
            listening: false,
            state: if cfg!(target_os = "linux") { State::Missing } else { State::Unsupported },
        }));
        #[cfg(target_os = "linux")]
        {
            let inner = inner.clone();
            std::thread::Builder::new()
                .name("controller".into())
                .spawn(move || linux::run(&inner, &on_command, &on_buttons))
                .expect("spawn controller thread");
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (on_command, on_buttons);
        Self { inner }
    }

    pub fn set_binding(&self, buttons: &[String], mode: HotkeyMode) {
        let mut inner = self.inner.lock().unwrap();
        inner.binding = Binding { mask: mask(buttons), mode, active: false };
    }

    pub fn set_listening(&self, listening: bool) {
        self.inner.lock().unwrap().listening = listening;
    }

    pub fn state(&self) -> State {
        self.inner.lock().unwrap().state
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{Buttons, Inner, State, names, parse_deck_report};
    use crate::engine::Command;
    use std::fs::{self, File};
    use std::io::{ErrorKind, Read};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::thread::sleep;
    use std::time::Duration;

    /// The Deck's built-in controller (Valve, product 0x1205), in sysfs uevent form.
    const DECK_HID_ID: &str = "HID_ID=0003:000028DE:00001205";
    /// How often to read while a binding is set: 125 Hz, plenty for a button.
    const POLL: Duration = Duration::from_millis(8);
    /// How often to look again when there's nothing to do.
    const IDLE: Duration = Duration::from_millis(500);
    const RESCAN: Duration = Duration::from_secs(3);

    pub fn run(
        inner: &Mutex<Inner>,
        on_command: &dyn Fn(Command),
        on_buttons: &dyn Fn(Vec<&'static str>),
    ) {
        let set_state = |s| inner.lock().unwrap().state = s;
        let _lock = loop {
            match take_lock() {
                Some(lock) => break lock,
                None => {
                    set_state(State::Busy);
                    sleep(RESCAN);
                }
            }
        };
        loop {
            set_state(State::Missing);
            let mut devices = open_devices();
            if devices.is_empty() {
                sleep(RESCAN);
                continue;
            }
            let mut held: Buttons = 0;
            'read: loop {
                let (wanted, listening) = {
                    let inner = inner.lock().unwrap();
                    (inner.binding.mask != 0 || inner.listening, inner.listening)
                };
                // Always drain, so reports don't pile up while idle and get
                // acted on late.
                let Some(latest) = drain(&mut devices) else { break 'read };
                if let Some(now) = latest {
                    set_state(State::Connected);
                    if wanted && now != held {
                        held = now;
                        if listening {
                            // Setting a new button: report it, don't record.
                            on_buttons(names(held));
                        } else if let Some(c) = inner.lock().unwrap().binding.update(held) {
                            on_command(c);
                        }
                    }
                }
                sleep(if wanted { POLL } else { IDLE });
            }
        }
    }

    /// Reads every waiting report. Returns the newest button state (None if
    /// nothing new), or None overall if a device went away (unplugged, or the
    /// node was replaced after resume).
    fn drain(devices: &mut [File]) -> Option<Option<Buttons>> {
        let mut latest = None;
        let mut report = [0u8; 64];
        for device in devices {
            loop {
                match device.read(&mut report) {
                    Ok(n) => {
                        if let Some(b) = parse_deck_report(&report[..n]) {
                            latest = Some(b);
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => return None,
                }
            }
        }
        Some(latest)
    }

    /// Holds the lock file for as long as the returned File lives.
    fn take_lock() -> Option<File> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let file = File::create(dir.join("dictator-controller.lock")).ok()?;
        file.try_lock().ok()?;
        Some(file)
    }

    /// Every hidraw node of the Deck's controller (it has several interfaces;
    /// only one sends state reports, and the others just stay quiet).
    fn open_devices() -> Vec<File> {
        let Ok(entries) = fs::read_dir("/sys/class/hidraw") else { return Vec::new() };
        entries
            .flatten()
            .filter(|e| {
                fs::read_to_string(e.path().join("device/uevent"))
                    .is_ok_and(|u| u.lines().any(|l| l.eq_ignore_ascii_case(DECK_HID_ID)))
            })
            .filter_map(|e| {
                fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(PathBuf::from("/dev").join(e.file_name()))
                    .ok()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(pressed: &[&str]) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0x01;
        r[2] = 0x09;
        r[3] = 64;
        for name in pressed {
            let (_, byte, bit) = BUTTONS.iter().find(|(b, _, _)| b == name).unwrap();
            r[*byte] |= 1 << bit;
        }
        r
    }

    #[test]
    fn reads_buttons_from_deck_reports() {
        let held = parse_deck_report(&report(&["L5", "A", "R4"])).unwrap();
        assert_eq!(names(held), ["A", "R4", "L5"]);
        assert_eq!(parse_deck_report(&report(&[])), Some(0));
    }

    #[test]
    fn ignores_other_reports() {
        let mut r = report(&["A"]);
        r[2] = 0x01; // the original Steam Controller's state report
        assert_eq!(parse_deck_report(&r), None);
        assert_eq!(parse_deck_report(&[1, 0, 9]), None);
    }

    #[test]
    fn button_bits_are_distinct() {
        for (i, a) in BUTTONS.iter().enumerate() {
            for b in &BUTTONS[i + 1..] {
                assert!((a.1, a.2) != (b.1, b.2), "{} and {} share a bit", a.0, b.0);
            }
        }
    }

    fn binding(buttons: &[&str], mode: HotkeyMode) -> Binding {
        let names: Vec<String> = buttons.iter().map(|s| s.to_string()).collect();
        Binding { mask: mask(&names), mode, active: false }
    }

    fn held(buttons: &[&str]) -> Buttons {
        parse_deck_report(&report(buttons)).unwrap()
    }

    #[test]
    fn hold_starts_and_stops() {
        let mut b = binding(&["L5"], HotkeyMode::Hold);
        assert_eq!(b.update(held(&["L5"])), Some(Command::Start));
        assert_eq!(b.update(held(&["L5", "A"])), None, "other buttons don't matter");
        assert_eq!(b.update(held(&["A"])), Some(Command::Stop));
        assert_eq!(b.update(held(&[])), None);
    }

    #[test]
    fn combos_need_every_button() {
        let mut b = binding(&["L4", "R4"], HotkeyMode::Toggle);
        assert_eq!(b.update(held(&["L4"])), None);
        assert_eq!(b.update(held(&["L4", "R4"])), Some(Command::Toggle));
        assert_eq!(b.update(held(&["R4"])), None, "toggle ignores release");
        assert_eq!(b.update(held(&["L4", "R4"])), Some(Command::Toggle));
    }

    #[test]
    fn empty_binding_never_fires() {
        let mut b = binding(&[], HotkeyMode::Hold);
        assert_eq!(b.update(held(&["A", "B"])), None);
        let mut b = binding(&["Not a button"], HotkeyMode::Hold);
        assert_eq!(b.update(held(&["A"])), None);
    }
}
