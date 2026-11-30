//! Consulta TARGETS da seleção CLIPBOARD via X11 (aviso `x-kde-passwordManagerHint`).

use std::time::{Duration, Instant};
use tracing::debug;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, ConnectionExt, CreateWindowAux, WindowClass};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::CURRENT_TIME;

pub const PASSWORD_MANAGER_HINT: &str = "x-kde-passwordManagerHint";

/// Abstração injetável (CI sem display usa o noop).
pub trait SelectionTargetsProbe: Send {
    fn clipboard_has_password_hint(&self) -> bool;
}

#[derive(Default)]
#[allow(dead_code)]
pub struct NoopSelectionTargets;

impl SelectionTargetsProbe for NoopSelectionTargets {
    fn clipboard_has_password_hint(&self) -> bool {
        false
    }
}

pub struct LiveSelectionTargets;

impl LiveSelectionTargets {
    pub fn new() -> Self {
        Self
    }
}

impl SelectionTargetsProbe for LiveSelectionTargets {
    fn clipboard_has_password_hint(&self) -> bool {
        match probe_password_hint(Duration::from_millis(150)) {
            Ok(found) => found,
            Err(e) => {
                debug!("X11 TARGETS indisponível ({}); prosseguindo sem aviso", e);
                false
            }
        }
    }
}

fn probe_password_hint(timeout: Duration) -> anyhow::Result<bool> {
    let (conn, screen_num) = match RustConnection::connect(None) {
        Ok(c) => c,
        Err(_) => return Ok(false),
    };
    let screen = &conn.setup().roots[screen_num];
    let win = conn.generate_id()?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        screen.root,
        -100,
        -100,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new(),
    )?;
    let clipboard = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    let targets_atom = conn.intern_atom(false, b"TARGETS")?.reply()?.atom;
    let hint_atom = conn
        .intern_atom(false, PASSWORD_MANAGER_HINT.as_bytes())?
        .reply()?
        .atom;
    let atom_type = conn.intern_atom(false, b"ATOM")?.reply()?.atom;

    conn.convert_selection(win, clipboard, targets_atom, targets_atom, CURRENT_TIME)?;
    conn.flush()?;

    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() >= deadline {
            let _ = conn.destroy_window(win);
            return Ok(false);
        }
        match conn.poll_for_event()? {
            None => {
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }
            Some(event) => {
                if let Event::SelectionNotify(sel) = event {
                    if sel.requestor != win {
                        continue;
                    }
                    if sel.property == x11rb::NONE {
                        let _ = conn.destroy_window(win);
                        return Ok(false);
                    }
                    let prop = conn
                        .get_property(false, win, sel.property, atom_type, 0, 1024)?
                        .reply()?;
                    let atoms: Vec<Atom> = prop
                        .value
                        .chunks_exact(4)
                        .map(|c| Atom::from(u32::from_ne_bytes([c[0], c[1], c[2], c[3]])))
                        .collect();
                    let has_hint = atoms.contains(&hint_atom);
                    let _ = conn.destroy_window(win);
                    let _ = conn.flush();
                    return Ok(has_hint);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_nunca_avisa() {
        let p = NoopSelectionTargets;
        assert!(!p.clipboard_has_password_hint());
    }
}
