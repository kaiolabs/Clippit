//! Leitura e escrita do ~/.config/clippit/corretor.conf (chave = valor),
//! o mesmo arquivo que o `clippit-correct` e a extensão do GNOME leem.

use std::io::Write;
use std::path::{Path, PathBuf};

pub type ConfResult = Result<(), String>;

pub fn path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("clippit")
        .join("corretor.conf")
}

pub fn contexts_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("clippit")
        .join("contextos")
}

pub fn get(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path()).ok()?;
    text.lines().find_map(|line| {
        let line = line.split('#').next()?.trim();
        let (k, v) = line.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

pub fn get_bool(key: &str, default: bool) -> bool {
    match get(key).as_deref() {
        Some("true") | Some("sim") | Some("1") => true,
        Some("false") | Some("nao") | Some("não") | Some("0") => false,
        _ => default,
    }
}

fn config_path_resolvido() -> PathBuf {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::canonicalize(&p).unwrap_or(p)
}

fn abrir_lock(p: &Path) -> Option<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(p.with_extension("conf.lock"))
        .ok()
}

/// Aplica várias trocas numa única leitura-escrita (mesmo cadeado e rename atômico).
pub fn set_many(updates: &[(&str, &str)]) -> ConfResult {
    if updates.is_empty() {
        return Ok(());
    }
    let p = config_path_resolvido();
    let lock = abrir_lock(&p);
    if let Some(l) = &lock {
        // Sem o cadeado (um sistema de arquivos que não o aceita) a gravação continua: ela é atômica de qualquer
        // jeito, e recusar salvar a escolha seria pior do que o raro cruzamento de duas janelas.
        if let Err(e) = l.lock() {
            eprintln!("⚠️  Não consegui trancar {}: {}", p.display(), e);
        }
    }

    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();

    for (key, value) in updates {
        let mut found = false;
        for line in lines.iter_mut() {
            let bare = line.split('#').next().unwrap_or("").trim();
            if let Some((k, _)) = bare.split_once('=') {
                if k.trim() == *key {
                    *line = format!("{key} = {value}");
                    found = true;
                    break;
                }
            }
        }
        if !found {
            lines.push(format!("{key} = {value}"));
        }
    }

    let body = lines.join("\n") + "\n";
    let tmp = p.with_extension(format!("conf.tmp{}", std::process::id()));
    let mut f = std::fs::File::create(&tmp)
        .map_err(|e| format!("Não consegui criar {}: {e}", tmp.display()))?;
    f.write_all(body.as_bytes())
        .map_err(|e| format!("Não consegui escrever {}: {e}", tmp.display()))?;
    f.sync_all()
        .map_err(|e| format!("Não consegui gravar {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Não consegui salvar {}: {e}", p.display())
    })?;
    drop(lock);
    Ok(())
}

/// Troca (ou acrescenta) uma chave mantendo o resto do arquivo como está.
pub fn set(key: &str, value: &str) {
    if let Err(e) = set_many(&[(key, value)]) {
        eprintln!("❌ {e}");
    }
}

/// Abre um arquivo ou pasta no app padrão do sistema.
pub fn open(path: &std::path::Path) {
    use gtk::gio::prelude::*;
    let uri = gtk::gio::File::for_path(path).uri();
    if let Err(e) =
        gtk::gio::AppInfo::launch_default_for_uri(&uri, None::<&gtk::gio::AppLaunchContext>)
    {
        eprintln!("❌ Não consegui abrir {}: {}", path.display(), e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    fn config_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    fn temp_config(rotulo: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "clippit-conf-{rotulo}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        dir
    }

    /// Várias gravações ao mesmo tempo (como duas janelas do painel) não podem perder nenhuma chave.
    #[test]
    fn concurrent_sets_keep_every_key() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("concurrent");

        let handles: Vec<_> = (0..8)
            .map(|t| {
                std::thread::spawn(move || {
                    for i in 0..25 {
                        set(&format!("atalho_t{t}_{i}"), "<Alt>x");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }

        let text = std::fs::read_to_string(path()).unwrap();
        for t in 0..8 {
            for i in 0..25 {
                assert!(
                    text.contains(&format!("atalho_t{t}_{i} = <Alt>x")),
                    "faltou atalho_t{t}_{i}"
                );
            }
        }
        let leftovers = std::fs::read_dir(dir.join("clippit"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_many_grava_todas_as_chaves_juntas() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("many-ok");
        set_many(&[("modelo_chat", "groq:a"), ("esforco_chat", "high")]).unwrap();
        let text = std::fs::read_to_string(path()).unwrap();
        assert!(text.contains("modelo_chat = groq:a"));
        assert!(text.contains("esforco_chat = high"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_many_falha_sem_malterar_o_arquivo() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("many-fail");
        let clippit = dir.join("clippit");
        std::fs::create_dir_all(&clippit).unwrap();
        std::fs::write(clippit.join("corretor.conf"), "a = 1\n").unwrap();
        let mut perms = std::fs::metadata(&clippit).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&clippit, perms).unwrap();
        let err = set_many(&[("b", "2")]).unwrap_err();
        assert!(!err.is_empty());
        let text = std::fs::read_to_string(path()).unwrap();
        assert_eq!(text.trim(), "a = 1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&clippit).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&clippit, p).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
