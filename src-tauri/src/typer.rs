//! Typing chat messages into the focused game, as if from a keyboard.
//!
//! Each message is: Enter (opens the chat box), the text, and Enter again if
//! auto-send is on. Typing runs on its own thread so a long message doesn't
//! hold up the engine.
//!
//! - Linux: a virtual keyboard through /dev/uinput. It works everywhere
//!   (Wayland, X11, gamescope on the Steam Deck) because it sits below the
//!   compositor. Access comes from Steam's udev rules (or the `input` group).
//!   It types US-layout key codes, so text is folded to ASCII first.
//! - Windows: SendInput with Unicode characters, so any text works. Windows
//!   won't let it type into a game running as administrator.

use anyhow::Result;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

/// A message to type.
pub struct Line {
    pub text: String,
    pub send: bool,
}

/// Wait after the opening Enter, so the game has opened its chat box before
/// the first letter arrives. Otherwise letters land as keybinds (W walks).
const OPEN_DELAY: Duration = Duration::from_millis(150);
/// Between key events. Games read input once a frame; this keeps fast typing
/// from getting ahead of slow frames.
const KEY_DELAY: Duration = Duration::from_millis(3);
/// After the device is created, before it's used: the compositor needs a
/// moment to notice a new keyboard.
#[cfg(target_os = "linux")]
const SETTLE: Duration = Duration::from_millis(300);

#[derive(Clone)]
pub struct Typer {
    tx: Sender<Line>,
}

impl Typer {
    /// Opens the keyboard and starts the typing thread. `on_error` gets any
    /// failure while typing.
    pub fn spawn(on_error: impl Fn(String) + Send + 'static) -> Result<Self> {
        let mut keyboard = platform::Keyboard::open()?;
        let (tx, rx) = mpsc::channel::<Line>();
        thread::Builder::new().name("typer".into()).spawn(move || {
            for line in rx {
                if let Err(e) = type_line(&mut keyboard, &line) {
                    on_error(format!("Couldn't type: {e:#}"));
                }
            }
        })?;
        Ok(Self { tx })
    }

    pub fn send(&self, line: Line) {
        let _ = self.tx.send(line);
    }
}

fn type_line(keyboard: &mut platform::Keyboard, line: &Line) -> Result<()> {
    keyboard.enter()?;
    thread::sleep(OPEN_DELAY);
    keyboard.text(&line.text)?;
    if line.send {
        thread::sleep(KEY_DELAY * 4);
        keyboard.enter()?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{KEY_DELAY, SETTLE};
    use crate::text::ascii_fold;
    use anyhow::{Context, Result};
    use evdev::uinput::VirtualDevice;
    use evdev::{AttributeSet, EventType, InputEvent, KeyCode};
    use std::thread;

    pub struct Keyboard {
        device: VirtualDevice,
    }

    impl Keyboard {
        pub fn open() -> Result<Self> {
            let mut keys = AttributeSet::<KeyCode>::new();
            for c in (0x20u8..0x7f).map(char::from) {
                if let Some((key, _)) = key_for(c) {
                    keys.insert(key);
                }
            }
            for key in [KeyCode::KEY_ENTER, KeyCode::KEY_LEFTSHIFT] {
                keys.insert(key);
            }
            let device = VirtualDevice::builder()
                .and_then(|b| b.name("Dictator keyboard").with_keys(&keys))
                .and_then(|b| b.build())
                .context(
                    "can't create a virtual keyboard (/dev/uinput). Installing Steam adds the \
                     permission; or add yourself to the input group",
                )?;
            thread::sleep(SETTLE);
            Ok(Self { device })
        }

        pub fn enter(&mut self) -> Result<()> {
            self.tap(KeyCode::KEY_ENTER, false)
        }

        pub fn text(&mut self, text: &str) -> Result<()> {
            for c in ascii_fold(text).chars() {
                if let Some((key, shift)) = key_for(c) {
                    self.tap(key, shift)?;
                }
            }
            Ok(())
        }

        fn tap(&mut self, key: KeyCode, shift: bool) -> Result<()> {
            if shift {
                self.key(KeyCode::KEY_LEFTSHIFT, 1)?;
            }
            self.key(key, 1)?;
            self.key(key, 0)?;
            if shift {
                self.key(KeyCode::KEY_LEFTSHIFT, 0)?;
            }
            Ok(())
        }

        fn key(&mut self, key: KeyCode, value: i32) -> Result<()> {
            self.device.emit(&[InputEvent::new(EventType::KEY.0, key.0, value)])?;
            thread::sleep(KEY_DELAY);
            Ok(())
        }
    }

    /// The US-layout key for a character, and whether it needs Shift.
    pub fn key_for(c: char) -> Option<(KeyCode, bool)> {
        use KeyCode as K;
        const LETTERS: [KeyCode; 26] = [
            K::KEY_A, K::KEY_B, K::KEY_C, K::KEY_D, K::KEY_E, K::KEY_F, K::KEY_G, K::KEY_H, K::KEY_I,
            K::KEY_J, K::KEY_K, K::KEY_L, K::KEY_M, K::KEY_N, K::KEY_O, K::KEY_P, K::KEY_Q, K::KEY_R,
            K::KEY_S, K::KEY_T, K::KEY_U, K::KEY_V, K::KEY_W, K::KEY_X, K::KEY_Y, K::KEY_Z,
        ];
        const DIGITS: [KeyCode; 10] = [
            K::KEY_0, K::KEY_1, K::KEY_2, K::KEY_3, K::KEY_4, K::KEY_5, K::KEY_6, K::KEY_7, K::KEY_8,
            K::KEY_9,
        ];
        Some(match c {
            'a'..='z' => (LETTERS[c as usize - 'a' as usize], false),
            'A'..='Z' => (LETTERS[c as usize - 'A' as usize], true),
            '0'..='9' => (DIGITS[c as usize - '0' as usize], false),
            ' ' => (K::KEY_SPACE, false),
            '!' => (K::KEY_1, true),
            '@' => (K::KEY_2, true),
            '#' => (K::KEY_3, true),
            '$' => (K::KEY_4, true),
            '%' => (K::KEY_5, true),
            '^' => (K::KEY_6, true),
            '&' => (K::KEY_7, true),
            '*' => (K::KEY_8, true),
            '(' => (K::KEY_9, true),
            ')' => (K::KEY_0, true),
            '-' => (K::KEY_MINUS, false),
            '_' => (K::KEY_MINUS, true),
            '=' => (K::KEY_EQUAL, false),
            '+' => (K::KEY_EQUAL, true),
            '[' => (K::KEY_LEFTBRACE, false),
            '{' => (K::KEY_LEFTBRACE, true),
            ']' => (K::KEY_RIGHTBRACE, false),
            '}' => (K::KEY_RIGHTBRACE, true),
            '\\' => (K::KEY_BACKSLASH, false),
            '|' => (K::KEY_BACKSLASH, true),
            ';' => (K::KEY_SEMICOLON, false),
            ':' => (K::KEY_SEMICOLON, true),
            '\'' => (K::KEY_APOSTROPHE, false),
            '"' => (K::KEY_APOSTROPHE, true),
            '`' => (K::KEY_GRAVE, false),
            '~' => (K::KEY_GRAVE, true),
            ',' => (K::KEY_COMMA, false),
            '<' => (K::KEY_COMMA, true),
            '.' => (K::KEY_DOT, false),
            '>' => (K::KEY_DOT, true),
            '/' => (K::KEY_SLASH, false),
            '?' => (K::KEY_SLASH, true),
            _ => return None,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_printable_ascii_char_has_a_key() {
            for c in (0x20u8..0x7f).map(char::from) {
                assert!(key_for(c).is_some(), "{c:?}");
            }
            assert_eq!(key_for('Q'), Some((KeyCode::KEY_Q, true)));
            assert_eq!(key_for('/'), Some((KeyCode::KEY_SLASH, false)));
            assert_eq!(key_for('\n'), None);
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::KEY_DELAY;
    use anyhow::{Result, bail};
    use std::thread;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_RETURN,
    };

    pub struct Keyboard;

    impl Keyboard {
        pub fn open() -> Result<Self> {
            Ok(Self)
        }

        pub fn enter(&mut self) -> Result<()> {
            // A real virtual key plus scan code: some games ignore Unicode
            // input for Enter.
            let scan = unsafe { MapVirtualKeyW(u32::from(VK_RETURN.0), MAPVK_VK_TO_VSC) } as u16;
            send(VK_RETURN, scan, KEYBD_EVENT_FLAGS(0))?;
            send(VK_RETURN, scan, KEYEVENTF_KEYUP)
        }

        pub fn text(&mut self, text: &str) -> Result<()> {
            for unit in text.encode_utf16() {
                send(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE)?;
                send(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)?;
            }
            Ok(())
        }
    }

    fn send(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> Result<()> {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        };
        // SAFETY: one well-formed INPUT, with its real size.
        let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
        if sent != 1 {
            bail!("Windows blocked the key press (is the game running as administrator?)");
        }
        thread::sleep(KEY_DELAY);
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    use anyhow::{Result, bail};

    pub struct Keyboard;

    impl Keyboard {
        pub fn open() -> Result<Self> {
            bail!("typing into games isn't supported on this system yet")
        }
        pub fn enter(&mut self) -> Result<()> {
            Ok(())
        }
        pub fn text(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
    }
}
