//! Consulta TARGETS e alvos extras da seleção CLIPBOARD via X11 (Xwayland).

use std::collections::HashSet;
use std::time::{Duration, Instant};
use tracing::debug;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, CreateWindowAux, WindowClass};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::CURRENT_TIME;

pub const PASSWORD_MANAGER_HINT: &str = "x-kde-passwordManagerHint";

const MAX_FORMATS: usize = 16;
const MAX_HTML_BYTES: usize = 256 * 1024;
const MAX_FILES: usize = 200;
const READ_PROP: &[u8] = b"CLIPPIT_READ";

const SKIP_TARGETS: &[&str] = &[
    "TARGETS",
    "TIMESTAMP",
    "SAVE_TARGETS",
    "MULTIPLE",
    "DELETE",
    "INSERT_PROPERTY",
    "INSERT_SELECTION",
    PASSWORD_MANAGER_HINT,
];

/// Abstração injetável (CI sem display usa o noop).
pub trait SelectionTargetsProbe: Send {
    fn clipboard_has_password_hint(&self) -> bool;
}

#[derive(Default, Clone)]
pub struct ClipboardX11Extras {
    pub formats: Vec<String>,
    pub html: Option<String>,
    pub files: Vec<String>,
    pub has_password_hint: bool,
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

    pub fn fetch_for_meta(&self, read_html: bool, read_files: bool) -> ClipboardX11Extras {
        match probe_clipboard_extras(Duration::from_millis(400), read_html, read_files) {
            Ok(x) => x,
            Err(e) => {
                debug!("X11 extras indisponível ({}); gravando sem metadados", e);
                ClipboardX11Extras::default()
            }
        }
    }
}

impl SelectionTargetsProbe for LiveSelectionTargets {
    fn clipboard_has_password_hint(&self) -> bool {
        match probe_clipboard_extras(Duration::from_millis(350), false, false) {
            Ok(found) => found.has_password_hint,
            Err(e) => {
                debug!("X11 TARGETS indisponível ({}); prosseguindo sem aviso", e);
                false
            }
        }
    }
}

struct X11Win {
    conn: RustConnection,
    win: u32,
    clipboard: Atom,
    prop: Atom,
    hint_atom: Atom,
    incr_atom: Atom,
}

impl X11Win {
    fn open() -> anyhow::Result<Self> {
        let (conn, screen_num) = RustConnection::connect(None)?;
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
        let prop = conn.intern_atom(false, READ_PROP)?.reply()?.atom;
        let hint_atom = conn
            .intern_atom(false, PASSWORD_MANAGER_HINT.as_bytes())?
            .reply()?
            .atom;
        let incr_atom = conn.intern_atom(false, b"INCR")?.reply()?.atom;
        conn.flush()?;
        Ok(Self {
            conn,
            win,
            clipboard,
            prop,
            hint_atom,
            incr_atom,
        })
    }

    fn drop_win(&self) {
        let _ = self.conn.destroy_window(self.win);
        let _ = self.conn.flush();
    }
}

fn probe_clipboard_extras(
    targets_timeout: Duration,
    read_html: bool,
    read_files: bool,
) -> anyhow::Result<ClipboardX11Extras> {
    let x = X11Win::open()?;
    let targets_atom = x.conn.intern_atom(false, b"TARGETS")?.reply()?.atom;
    let atom_type = x.conn.intern_atom(false, b"ATOM")?.reply()?.atom;

    x.conn
        .convert_selection(x.win, x.clipboard, targets_atom, x.prop, CURRENT_TIME)?;
    x.conn.flush()?;

    let atoms = match wait_and_read_atoms(&x, atom_type, targets_timeout)? {
        Some(a) => a,
        None => {
            x.drop_win();
            return Ok(ClipboardX11Extras::default());
        }
    };

    let mut has_hint = false;
    let mut names = Vec::new();
    for a in &atoms {
        if *a == x.hint_atom {
            has_hint = true;
            continue;
        }
        let name = x
            .conn
            .get_atom_name(*a)
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.name).into_owned());
        if let Some(n) = name {
            if !n.is_empty() {
                names.push(n);
            }
        }
    }

    let formats = normalize_formats(&names);
    let mut out = ClipboardX11Extras {
        formats: formats.clone(),
        has_password_hint: has_hint,
        ..Default::default()
    };

    if read_html && formats.iter().any(|f| f == "text/html") {
        if let Ok(html) = read_string_target(&x, b"text/html", Duration::from_millis(400)) {
            out.html = html;
        }
    }
    if read_files && formats.iter().any(|f| f == "text/uri-list") {
        if let Ok(raw) = read_bytes_target(&x, b"text/uri-list", Duration::from_millis(400)) {
            out.files = parse_uri_list(&raw);
        }
    }

    x.drop_win();
    Ok(out)
}

fn normalize_formats(names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for name in names {
        if SKIP_TARGETS.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            continue;
        }
        let norm = if name.eq_ignore_ascii_case("UTF8_STRING") {
            "text/plain;charset=utf-8".to_string()
        } else if !name.contains('/') {
            continue;
        } else {
            name.clone()
        };
        if seen.insert(norm.clone()) {
            out.push(norm);
        }
        if out.len() >= MAX_FORMATS {
            break;
        }
    }
    out
}

fn wait_selection(x: &X11Win, timeout: Duration) -> anyhow::Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() >= deadline {
            return Ok(false);
        }
        match x.conn.poll_for_event()? {
            None => {
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }
            Some(event) => {
                if let Event::SelectionNotify(sel) = event {
                    if sel.requestor != x.win {
                        continue;
                    }
                    return Ok(sel.property != x11rb::NONE);
                }
            }
        }
    }
}

fn wait_and_read_atoms(
    x: &X11Win,
    atom_type: Atom,
    timeout: Duration,
) -> anyhow::Result<Option<Vec<Atom>>> {
    if !wait_selection(x, timeout)? {
        return Ok(None);
    }
    let prop = x
        .conn
        .get_property(false, x.win, x.prop, atom_type, 0, 1024)?
        .reply()?;
    if prop.type_ == x.incr_atom {
        return Ok(None);
    }
    let atoms: Vec<Atom> = prop
        .value
        .chunks_exact(4)
        .map(|c| Atom::from(u32::from_ne_bytes([c[0], c[1], c[2], c[3]])))
        .collect();
    Ok(Some(atoms))
}

fn read_bytes_target(x: &X11Win, target: &[u8], timeout: Duration) -> anyhow::Result<Vec<u8>> {
    let target_atom = x.conn.intern_atom(false, target)?.reply()?.atom;
    x.conn.delete_property(x.win, x.prop).ok();
    x.conn
        .convert_selection(x.win, x.clipboard, target_atom, x.prop, CURRENT_TIME)?;
    x.conn.flush()?;
    if !wait_selection(x, timeout)? {
        return Ok(Vec::new());
    }
    let prop = x
        .conn
        .get_property(
            true,
            x.win,
            x.prop,
            AtomEnum::ANY,
            0,
            (MAX_HTML_BYTES / 4) as u32,
        )?
        .reply()?;
    if prop.type_ == x.incr_atom || prop.value.len() > MAX_HTML_BYTES {
        return Ok(Vec::new());
    }
    Ok(prop.value)
}

fn read_string_target(
    x: &X11Win,
    target: &[u8],
    timeout: Duration,
) -> anyhow::Result<Option<String>> {
    let bytes = read_bytes_target(x, target, timeout)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

fn parse_uri_list(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw);
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("file://") {
            let path = percent_decode_path(rest);
            if path.starts_with('/') && out.len() < MAX_FILES {
                out.push(path);
            }
        }
    }
    out
}

fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_nunca_avisa() {
        let p = NoopSelectionTargets;
        assert!(!p.clipboard_has_password_hint());
    }

    #[test]
    fn normaliza_formatos_e_uri_list() {
        let f = normalize_formats(&[
            "UTF8_STRING".to_string(),
            "text/html".to_string(),
            "TARGETS".to_string(),
            "text/html".to_string(),
        ]);
        assert_eq!(f, vec!["text/plain;charset=utf-8", "text/html"]);
        let files = parse_uri_list(b"file:///tmp/a.txt\n#coment\nfile://%2Fhome%2Fu/x\nhttp://x\n");
        assert_eq!(files, vec!["/tmp/a.txt", "/home/u/x"]);
    }
}
