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

fn chave_valor_linha(line: &str) -> Option<(&str, &str)> {
    let bare = line.split('#').next()?.trim();
    if bare.is_empty() {
        return None;
    }
    let (k, v) = bare.split_once('=')?;
    Some((k.trim(), v.trim()))
}

pub fn get(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path()).ok()?;
    let mut ultimo = None;
    for line in text.lines() {
        if let Some((k, v)) = chave_valor_linha(line) {
            if k == key {
                ultimo = Some(v.to_string());
            }
        }
    }
    ultimo
}

pub(crate) fn valor_bool(texto: &str) -> Option<bool> {
    match texto.trim().to_lowercase().as_str() {
        "true" | "1" | "sim" | "on" | "ligado" | "yes" => Some(true),
        "false" | "0" | "nao" | "não" | "off" | "desligado" => Some(false),
        _ => None,
    }
}

pub fn get_bool(key: &str, default: bool) -> bool {
    get(key).as_deref().and_then(valor_bool).unwrap_or(default)
}

fn sanitizar_chave(key: &str) -> Option<String> {
    let k = key.trim();
    if k.is_empty() {
        eprintln!("⚠️  Chave vazia ignorada na gravação do corretor.conf");
        return None;
    }
    if k.contains(['=', ' ', '\n', '\r', '\0']) {
        eprintln!(
            "⚠️  Chave inválida ignorada na gravação do corretor.conf: {:?}",
            key
        );
        return None;
    }
    Some(k.to_string())
}

fn sanitizar_valor(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '\0' => ' ',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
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
        let Some(key) = sanitizar_chave(key) else {
            continue;
        };
        let value = sanitizar_valor(value);
        let mut indices = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if let Some((k, _)) = chave_valor_linha(line) {
                if k == key {
                    indices.push(i);
                }
            }
        }
        if let Some(&last) = indices.last() {
            lines[last] = format!("{key} = {value}");
            for &i in indices[..indices.len() - 1].iter().rev() {
                lines.remove(i);
            }
        } else {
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
        std::fs::create_dir_all(dir.join("clippit")).unwrap();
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

    #[test]
    fn get_bool_vocabulario_completo() {
        assert_eq!(valor_bool("OFF"), Some(false));
        assert_eq!(valor_bool("Desligado"), Some(false));
        assert_eq!(valor_bool("ON"), Some(true));
        assert_eq!(valor_bool("Ligado"), Some(true));
        assert_eq!(valor_bool("yes"), Some(true));
        assert_eq!(valor_bool("lixo"), None);
    }

    #[test]
    fn valor_com_quebra_nao_cria_linha_extra() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("newline-val");
        set_many(&[("x", "a\nb")]).unwrap();
        let text = std::fs::read_to_string(path()).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert_eq!(get("x").as_deref(), Some("a b"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn get_devolve_ultima_chave_duplicada() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("dup-get");
        let p = path();
        std::fs::write(
            &p,
            "# comentário\na = 1\nmodelo_chat = velho\nmodelo_chat = novo\n",
        )
        .unwrap();
        assert_eq!(get("modelo_chat").as_deref(), Some("novo"));
        assert_eq!(get("a").as_deref(), Some("1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_many_atualiza_ultima_e_remove_duplicatas() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("dup-set");
        let p = path();
        std::fs::write(
            &p,
            "# topo\nmodelo_chat = um\n# meio\nmodelo_chat = dois\noutra = x\n",
        )
        .unwrap();
        set_many(&[("modelo_chat", "tres")]).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.starts_with("# topo\n"));
        assert!(text.contains("outra = x"));
        assert_eq!(text.matches("modelo_chat").count(), 1);
        assert!(text.contains("modelo_chat = tres"));
        assert_eq!(get("modelo_chat").as_deref(), Some("tres"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chave_prefixo_nao_colide() {
        let _guard = config_lock().lock().unwrap();
        let dir = temp_config("prefix");
        std::fs::write(path(), "modelo_chat = a\nmodelo_chat_x = b\n").unwrap();
        set_many(&[("modelo_chat", "c")]).unwrap();
        assert_eq!(get("modelo_chat").as_deref(), Some("c"));
        assert_eq!(get("modelo_chat_x").as_deref(), Some("b"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
