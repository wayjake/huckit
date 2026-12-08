//! Turning keys, pastes and mouse events into the bytes a terminal program
//! expects.

use alacritty_terminal::term::TermMode;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2};

fn letter(key: Key) -> Option<char> {
    use Key::*;
    Some(match key {
        A => 'a', B => 'b', C => 'c', D => 'd', E => 'e', F => 'f', G => 'g', H => 'h',
        I => 'i', J => 'j', K => 'k', L => 'l', M => 'm', N => 'n', O => 'o', P => 'p',
        Q => 'q', R => 'r', S => 's', T => 't', U => 'u', V => 'v', W => 'w', X => 'x',
        Y => 'y', Z => 'z',
        _ => return None,
    })
}

fn digit(key: Key) -> Option<char> {
    use Key::*;
    Some(match key {
        Num0 => '0', Num1 => '1', Num2 => '2', Num3 => '3', Num4 => '4',
        Num5 => '5', Num6 => '6', Num7 => '7', Num8 => '8', Num9 => '9',
        _ => return None,
    })
}

/// Bytes for a key press, or `None` when the key should be left to the text
/// event (plain printable characters) or isn't meant for the terminal.
///
/// Option is treated as Meta, as most terminals set up for Claude Code do.
pub fn encode_key(key: Key, m: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let param = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.ctrl as u8;
    let cursor_key = |c: char| -> Vec<u8> {
        if param > 1 {
            format!("\x1b[1;{param}{c}")
        } else if app_cursor {
            format!("\x1bO{c}")
        } else {
            format!("\x1b[{c}")
        }
        .into_bytes()
    };
    let tilde = |n: u8| -> Vec<u8> {
        if param > 1 { format!("\x1b[{n};{param}~") } else { format!("\x1b[{n}~") }.into_bytes()
    };
    let ss3 = |c: char| -> Vec<u8> {
        if param > 1 { format!("\x1b[1;{param}{c}") } else { format!("\x1bO{c}") }.into_bytes()
    };
    let cmd = m.mac_cmd || (m.command && !m.ctrl);
    let only_alt = m.alt && !m.ctrl && !m.shift && !cmd;

    let bytes = match key {
        // Shift+Enter and Option+Enter both send ESC CR, which Claude Code
        // (and zsh) treat as "insert a newline" rather than submit.
        Key::Enter => if m.shift || m.alt { b"\x1b\r".to_vec() } else { b"\r".to_vec() },
        Key::Tab => if m.shift { b"\x1b[Z".to_vec() } else { b"\t".to_vec() },
        Key::Backspace => {
            if cmd {
                vec![0x15] // delete to start of line
            } else if m.alt {
                b"\x1b\x7f".to_vec()
            } else if m.ctrl {
                vec![0x08]
            } else {
                vec![0x7f]
            }
        }
        Key::Escape => vec![0x1b],
        Key::ArrowLeft if cmd => vec![0x01],
        Key::ArrowRight if cmd => vec![0x05],
        Key::ArrowLeft if only_alt => b"\x1bb".to_vec(),
        Key::ArrowRight if only_alt => b"\x1bf".to_vec(),
        Key::ArrowUp => cursor_key('A'),
        Key::ArrowDown => cursor_key('B'),
        Key::ArrowRight => cursor_key('C'),
        Key::ArrowLeft => cursor_key('D'),
        Key::Home => cursor_key('H'),
        Key::End => cursor_key('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => ss3('P'),
        Key::F2 => ss3('Q'),
        Key::F3 => ss3('R'),
        Key::F4 => ss3('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        _ if cmd => return None,
        _ if m.ctrl => {
            let byte = if let Some(c) = letter(key) {
                c as u8 - b'a' + 1
            } else {
                match key {
                    Key::Space | Key::Num2 => 0,
                    Key::OpenBracket => 0x1b,
                    Key::Backslash => 0x1c,
                    Key::CloseBracket => 0x1d,
                    Key::Slash | Key::Minus => 0x1f,
                    _ => return None,
                }
            };
            if m.alt { vec![0x1b, byte] } else { vec![byte] }
        }
        _ if m.alt => {
            let c = letter(key).or_else(|| digit(key))?;
            let c = if m.shift { c.to_ascii_uppercase() } else { c };
            vec![0x1b, c as u8]
        }
        _ => return None,
    };
    Some(bytes)
}

/// A ⌘ key for Huckit's editor, which reads ⌘ as the Super modifier: CSI-u
/// for characters and modified CSI for arrows, as the kitty keyboard
/// protocol sends them. Other programs never get these.
pub fn encode_super(key: Key, m: Modifiers) -> Option<Vec<u8>> {
    let param = 9 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.ctrl as u8;
    let csi = |c: char| format!("\x1b[1;{param}{c}").into_bytes();
    let code = |n: u32| format!("\x1b[{n};{param}u").into_bytes();
    Some(match key {
        Key::ArrowUp => csi('A'),
        Key::ArrowDown => csi('B'),
        Key::ArrowRight => csi('C'),
        Key::ArrowLeft => csi('D'),
        Key::Home => csi('H'),
        Key::End => csi('F'),
        Key::Backspace => code(127),
        Key::Delete => format!("\x1b[3;{param}~").into_bytes(),
        Key::Enter => code(13),
        Key::Tab => code(9),
        Key::Slash => code('/' as u32),
        Key::Comma => code(',' as u32),
        Key::Period => code('.' as u32),
        Key::Semicolon => code(';' as u32),
        Key::Backslash => code('\\' as u32),
        _ => code(letter(key).or_else(|| digit(key))? as u32),
    })
}

/// Esc for Huckit's editor, as a CSI-u key. A bare ESC byte followed
/// quickly by another key reads as ⌥ and that key (vim's `Esc :w`).
pub const EDITOR_ESCAPE: &[u8] = b"\x1b[27u";

pub fn encode_paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Strip anything that would end the paste early.
        let text = text.replace("\x1b[201~", "");
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "").into_bytes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left = 0,
    Middle = 1,
    Right = 2,
    WheelUp = 64,
    WheelDown = 65,
}

/// A mouse report for programs that asked for mouse events.
pub fn encode_mouse(
    button: MouseButton,
    pressed: bool,
    motion: bool,
    col: usize,
    line: usize,
    m: Modifiers,
    mode: TermMode,
) -> Vec<u8> {
    let mut code = button as u8;
    if motion {
        code += 32;
    }
    code += 4 * m.shift as u8 + 8 * m.alt as u8 + 16 * m.ctrl as u8;
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        format!("\x1b[<{code};{};{}{end}", col + 1, line + 1).into_bytes()
    } else {
        // Legacy encoding: releases are button 3, coordinates are capped.
        if !pressed {
            code = (code & !3) | 3;
        }
        let pos = |v: usize| (v.min(222) + 1 + 32) as u8;
        vec![0x1b, b'[', b'M', 32 + code, pos(col), pos(line)]
    }
}

/// On a Mac, Control-click is a right-click. Without it a one-button mouse (a
/// Magic Mouse set up that way) has no way to open a context menu, and egui
/// doesn't make the switch itself. So a primary press with Control (and not
/// ⌘, which opens links) becomes a secondary one where `menus(pos)` says
/// context menus live, and so does the release that ends it. `held` carries
/// that press to its release, which may come after Control is let go.
pub fn control_click_as_secondary(events: &mut [Event], held: &mut bool, menus: impl Fn(Pos2) -> bool) {
    for event in events {
        let Event::PointerButton { pos, button: button @ PointerButton::Primary, pressed, modifiers } = event else {
            continue;
        };
        if *pressed {
            *held = modifiers.ctrl && !modifiers.mac_cmd && menus(*pos);
            if *held {
                *button = PointerButton::Secondary;
            }
        } else if std::mem::take(held) {
            *button = PointerButton::Secondary;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;

    fn mods(f: impl FnOnce(&mut Modifiers)) -> Modifiers {
        let mut m = Modifiers::NONE;
        f(&mut m);
        m
    }

    fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
    }

    fn buttons(events: &[Event]) -> Vec<PointerButton> {
        events.iter().filter_map(|e| if let Event::PointerButton { button, .. } = e { Some(*button) } else { None }).collect()
    }

    #[test]
    fn control_click_is_a_right_click_where_menus_are() {
        let ctrl = mods(|m| m.ctrl = true);
        let menus = |p: Pos2| p.x < 100.0;
        let (menu, term) = (Pos2::new(50.0, 10.0), Pos2::new(500.0, 10.0));
        let mut held = false;

        let mut events = [button(menu, true, ctrl), button(menu, false, ctrl)];
        control_click_as_secondary(&mut events, &mut held, menus);
        assert_eq!(buttons(&events), [PointerButton::Secondary; 2]);

        // Over the terminal, programs reading the mouse still get Control-left.
        let mut events = [button(term, true, ctrl), button(term, false, ctrl)];
        control_click_as_secondary(&mut events, &mut held, menus);
        assert_eq!(buttons(&events), [PointerButton::Primary; 2]);

        // Plain and ⌘ clicks are left alone.
        let cmd = mods(|m| {
            m.ctrl = true;
            m.mac_cmd = true;
            m.command = true;
        });
        for m in [NONE, cmd] {
            let mut events = [button(menu, true, m), button(menu, false, m)];
            control_click_as_secondary(&mut events, &mut held, menus);
            assert_eq!(buttons(&events), [PointerButton::Primary; 2]);
        }

        // Letting go of Control first, in a later frame, still ends the right-click.
        let mut events = [button(menu, true, ctrl)];
        control_click_as_secondary(&mut events, &mut held, menus);
        let mut events = [button(menu, false, NONE)];
        control_click_as_secondary(&mut events, &mut held, menus);
        assert_eq!(buttons(&events), [PointerButton::Secondary]);
        assert!(!held);
    }

    fn key(k: Key, m: Modifiers) -> Vec<u8> {
        encode_key(k, m, TermMode::empty()).unwrap()
    }

    #[test]
    fn basics() {
        assert_eq!(key(Key::Enter, NONE), b"\r");
        assert_eq!(key(Key::Enter, mods(|m| m.shift = true)), b"\x1b\r");
        assert_eq!(key(Key::Tab, mods(|m| m.shift = true)), b"\x1b[Z");
        assert_eq!(key(Key::Backspace, NONE), b"\x7f");
        assert_eq!(key(Key::Escape, NONE), b"\x1b");
        assert_eq!(encode_key(Key::A, NONE, TermMode::empty()), None);
    }

    #[test]
    fn control_and_meta() {
        assert_eq!(key(Key::C, mods(|m| m.ctrl = true)), [3]);
        assert_eq!(key(Key::B, mods(|m| m.alt = true)), b"\x1bb");
        assert_eq!(key(Key::ArrowLeft, mods(|m| m.alt = true)), b"\x1bb");
    }

    #[test]
    fn arrows_follow_cursor_mode() {
        assert_eq!(key(Key::ArrowUp, NONE), b"\x1b[A");
        assert_eq!(encode_key(Key::ArrowUp, NONE, TermMode::APP_CURSOR).unwrap(), b"\x1bOA");
        assert_eq!(key(Key::ArrowUp, mods(|m| m.shift = true)), b"\x1b[1;2A");
    }

    #[test]
    fn command_keys_are_not_sent() {
        let cmd = mods(|m| {
            m.mac_cmd = true;
            m.command = true;
        });
        assert_eq!(encode_key(Key::T, cmd, TermMode::empty()), None);
        assert_eq!(key(Key::ArrowLeft, cmd), [0x01]);
    }

    #[test]
    fn super_keys() {
        assert_eq!(encode_super(Key::S, NONE).unwrap(), b"\x1b[115;9u");
        assert_eq!(encode_super(Key::Z, mods(|m| m.shift = true)).unwrap(), b"\x1b[122;10u");
        assert_eq!(encode_super(Key::ArrowUp, NONE).unwrap(), b"\x1b[1;9A");
        assert_eq!(encode_super(Key::Backspace, NONE).unwrap(), b"\x1b[127;9u");
        assert_eq!(encode_super(Key::F5, NONE), None);
    }

    #[test]
    fn paste() {
        assert_eq!(encode_paste("a\nb", TermMode::empty()), b"a\rb");
        assert_eq!(encode_paste("a\nb", TermMode::BRACKETED_PASTE), b"\x1b[200~a\nb\x1b[201~");
    }

    #[test]
    fn mouse() {
        let sgr = TermMode::SGR_MOUSE;
        assert_eq!(encode_mouse(MouseButton::Left, true, false, 4, 2, NONE, sgr), b"\x1b[<0;5;3M");
        assert_eq!(encode_mouse(MouseButton::WheelUp, true, false, 0, 0, NONE, sgr), b"\x1b[<64;1;1M");
        assert_eq!(
            encode_mouse(MouseButton::Left, false, false, 0, 0, NONE, TermMode::empty()),
            [0x1b, b'[', b'M', 35, 33, 33]
        );
    }
}
