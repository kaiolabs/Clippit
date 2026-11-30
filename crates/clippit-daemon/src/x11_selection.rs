//! Consulta TARGETS e alvos extras da seleção CLIPBOARD via X11 (Xwayland).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::debug;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, CreateWindowAux, WindowClass};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::CURRENT_TIME;

pub const PASSWORD_MANAGER_HINT: &str = "x-kde-passwordManagerHint";

static X11_CONNECTS: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
pub fn x11_connections_total() -> u64 {
    X11_CONNECTS.load(Ordering::Relaxed)
}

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

struct X11Win {
    conn: RustConnection,
    win: u32,
    clipboard: Atom,
    prop: Atom,
    hint_atom: Atom,
    incr_atom: Atom,
    targets_atom: Atom,
    atom_type: Atom,
    html_atom: Atom,
    uri_list_atom: Atom,
    atom_names: HashMap<Atom, String>,
}

impl X11Win {
    fn connect_new() -> anyhow::Result<Self> {
        let n = X11_CONNECTS.fetch_add(1, Ordering::Relaxed) + 1;
        if std::env::var_os("CLIPPIT_X11_MEASURE").is_some() {
            tracing::info!("X11: nova conexão (#{n})");
        } else {
            debug!("X11: nova conexão (#{n})");
        }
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
        let targets_atom = conn.intern_atom(false, b"TARGETS")?.reply()?.atom;
        let atom_type = conn.intern_atom(false, b"ATOM")?.reply()?.atom;
        let html_atom = conn.intern_atom(false, b"text/html")?.reply()?.atom;
        let uri_list_atom = conn.intern_atom(false, b"text/uri-list")?.reply()?.atom;
        conn.flush()?;
        Ok(Self {
            conn,
            win,
            clipboard,
            prop,
            hint_atom,
            incr_atom,
            targets_atom,
            atom_type,
            html_atom,
            uri_list_atom,
            atom_names: HashMap::new(),
        })
    }

    fn atom_name(&mut self, a: Atom) -> Option<String> {
        if let Some(n) = self.atom_names.get(&a) {
            return Some(n.clone());
        }
        let name = self
            .conn
            .get_atom_name(a)
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.name).into_owned())
            .filter(|n| !n.is_empty())?;
        self.atom_names.insert(a, name.clone());
        Some(name)
    }

    fn prepare_request(&mut self) -> anyhow::Result<()> {
        self.conn.delete_property(self.win, self.prop).ok();
        loop {
            match self.conn.poll_for_event()? {
                None => break,
                Some(Event::SelectionNotify(sel)) if sel.requestor == self.win => {}
                Some(_) => {}
            }
        }
        self.conn.flush()?;
        Ok(())
    }

    fn query_targets(&mut self, timeout: Duration) -> anyhow::Result<ClipboardX11Extras> {
        self.prepare_request()?;
        let requestor = self.win;
        self.conn.convert_selection(
            self.win,
            self.clipboard,
            self.targets_atom,
            self.prop,
            CURRENT_TIME,
        )?;
        self.conn.flush()?;

        let atoms = match wait_and_read_atoms(self, self.atom_type, requestor, timeout)? {
            Some(a) => a,
            None => return Ok(ClipboardX11Extras::default()),
        };

        let mut has_hint = false;
        let mut names = Vec::new();
        for a in &atoms {
            if *a == self.hint_atom {
                has_hint = true;
                continue;
            }
            if let Some(n) = self.atom_name(*a) {
                names.push(n);
            }
        }

        let formats = normalize_formats(&names);
        Ok(ClipboardX11Extras {
            formats,
            has_password_hint: has_hint,
            ..Default::default()
        })
    }

    fn read_html(&mut self, timeout: Duration) -> anyhow::Result<Option<String>> {
        read_string_target(self, self.html_atom, timeout)
    }

    fn read_uri_list(&mut self, timeout: Duration) -> anyhow::Result<Vec<String>> {
        let bytes = read_bytes_target(self, self.uri_list_atom, timeout)?;
        Ok(parse_uri_list(&bytes))
    }
}

enum RoundCache {
    Fresh,
    Hit(ClipboardX11Extras),
    Miss,
}

struct LiveSelectionInner {
    x11: Option<X11Win>,
    round: RoundCache,
}

pub struct LiveSelectionTargets {
    inner: Mutex<LiveSelectionInner>,
}

impl LiveSelectionTargets {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(LiveSelectionInner {
                x11: None,
                round: RoundCache::Fresh,
            }),
        }
    }

    /// Invalida o cache de TARGETS da rodada atual (chamar a cada ciclo do monitor).
    pub fn invalidate_round(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.round = RoundCache::Fresh;
    }

    fn ensure_x11(g: &mut LiveSelectionInner) -> Option<&mut X11Win> {
        if g.x11.is_none() {
            match X11Win::connect_new() {
                Ok(x) => g.x11 = Some(x),
                Err(e) => {
                    debug!("X11 indisponível ({}); gravando sem metadados", e);
                    return None;
                }
            }
        }
        g.x11.as_mut()
    }

    fn discard_x11(g: &mut LiveSelectionInner) {
        g.x11 = None;
    }

    /// Uma consulta TARGETS por rodada; compartilhada entre privacidade e metadados.
    pub fn round_targets(&self) -> ClipboardX11Extras {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let RoundCache::Hit(ref extras) = g.round {
            return extras.clone();
        }
        if matches!(g.round, RoundCache::Miss) {
            return ClipboardX11Extras::default();
        }

        let extras = {
            let Some(x) = Self::ensure_x11(&mut g) else {
                g.round = RoundCache::Miss;
                return ClipboardX11Extras::default();
            };
            match x.query_targets(Duration::from_millis(400)) {
                Ok(ex) => ex,
                Err(e) => {
                    debug!("X11 TARGETS falhou ({}); descartando conexão", e);
                    Self::discard_x11(&mut g);
                    g.round = RoundCache::Miss;
                    return ClipboardX11Extras::default();
                }
            }
        };
        g.round = RoundCache::Hit(extras.clone());
        extras
    }

    pub fn fetch_for_meta(&self, read_html: bool, read_files: bool) -> ClipboardX11Extras {
        let mut base = self.round_targets();
        let need_html = read_html && base.formats.iter().any(|f| f == "text/html");
        let need_files = read_files && base.formats.iter().any(|f| f == "text/uri-list");
        if !need_html && !need_files {
            return base;
        }

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(x) = Self::ensure_x11(&mut g) else {
            return base;
        };

        if need_html {
            match x.read_html(Duration::from_millis(400)) {
                Ok(html) => base.html = html,
                Err(e) => {
                    debug!("X11 text/html falhou ({}); descartando conexão", e);
                    Self::discard_x11(&mut g);
                }
            }
        }
        if need_files && g.x11.is_some() {
            let x = g.x11.as_mut().unwrap();
            match x.read_uri_list(Duration::from_millis(400)) {
                Ok(files) => base.files = files,
                Err(e) => {
                    debug!("X11 uri-list falhou ({}); descartando conexão", e);
                    Self::discard_x11(&mut g);
                }
            }
        }
        if let RoundCache::Hit(ref mut hit) = g.round {
            *hit = base.clone();
        }
        base
    }

    /// Só arquivos (caminho sem texto); usa o mesmo cache de rodada + leitura uri-list.
    pub fn fetch_files_only(&self) -> Vec<String> {
        let base = self.round_targets();
        if base.files.is_empty() && base.formats.iter().any(|f| f == "text/uri-list") {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(x) = Self::ensure_x11(&mut g) else {
                return Vec::new();
            };
            match x.read_uri_list(Duration::from_millis(400)) {
                Ok(files) => {
                    if let RoundCache::Hit(ref mut hit) = g.round {
                        hit.files = files.clone();
                    }
                    return files;
                }
                Err(e) => {
                    debug!("X11 uri-list falhou ({}); descartando conexão", e);
                    Self::discard_x11(&mut g);
                }
            }
        }
        base.files
    }
}

impl Default for LiveSelectionTargets {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionTargetsProbe for LiveSelectionTargets {
    fn clipboard_has_password_hint(&self) -> bool {
        self.round_targets().has_password_hint
    }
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

fn wait_selection(x: &X11Win, expected_requestor: u32, timeout: Duration) -> anyhow::Result<bool> {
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
                    if sel.requestor != expected_requestor {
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
    expected_requestor: u32,
    timeout: Duration,
) -> anyhow::Result<Option<Vec<Atom>>> {
    if !wait_selection(x, expected_requestor, timeout)? {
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

fn read_bytes_target(
    x: &mut X11Win,
    target_atom: Atom,
    timeout: Duration,
) -> anyhow::Result<Vec<u8>> {
    let requestor = x.win;
    x.prepare_request()?;
    x.conn
        .convert_selection(x.win, x.clipboard, target_atom, x.prop, CURRENT_TIME)?;
    x.conn.flush()?;
    if !wait_selection(x, requestor, timeout)? {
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
    x: &mut X11Win,
    target_atom: Atom,
    timeout: Duration,
) -> anyhow::Result<Option<String>> {
    let bytes = read_bytes_target(x, target_atom, timeout)?;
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

    #[test]
    fn round_cache_compartilhado_sem_segunda_consulta() {
        let before = x11_connections_total();
        let t = LiveSelectionTargets::new();
        t.invalidate_round();
        let a = t.round_targets();
        let b = t.round_targets();
        assert_eq!(a.formats, b.formats);
        assert_eq!(a.has_password_hint, b.has_password_hint);
        t.invalidate_round();
        let c = t.round_targets();
        assert_eq!(c.formats, a.formats);
        let _ = x11_connections_total().saturating_sub(before);
    }
}
