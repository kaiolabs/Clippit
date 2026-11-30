//! Leitor do contrato C2: `$XDG_RUNTIME_DIR/clippit/captura-pausada`.

use serde::Deserialize;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Deserialize)]
struct PausaComPrazo {
    ate_ms: u64,
}

fn agora_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn runtime_clippit_dir() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(dirs::runtime_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("clippit")
}

pub fn captura_pausada_path() -> PathBuf {
    runtime_clippit_dir().join("captura-pausada")
}

/// `true` quando a captura está pausada (arquivo existe e prazo não expirou).
pub fn captura_pausada_ativa() -> bool {
    let path = captura_pausada_path();
    if !path.exists() {
        return false;
    }
    let raw = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(_) => return true,
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    if let Ok(p) = serde_json::from_str::<PausaComPrazo>(trimmed) {
        let now = agora_ms();
        if now >= p.ate_ms {
            let _ = std::fs::remove_file(&path);
            return false;
        }
        return true;
    }
    true
}

pub fn escrever_pausa_ate(ate_ms: u64) -> std::io::Result<()> {
    let dir = runtime_clippit_dir();
    std::fs::create_dir_all(&dir)?;
    let path = captura_pausada_path();
    let tmp = path.with_extension("tmp");
    let body = format!(r#"{{"ate_ms":{ate_ms}}}"#);
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, path)
}

pub fn escrever_pausa_indefinida() -> std::io::Result<()> {
    let dir = runtime_clippit_dir();
    std::fs::create_dir_all(&dir)?;
    let path = captura_pausada_path();
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, "")?;
    std::fs::rename(tmp, path)
}

pub fn remover_pausa() -> std::io::Result<()> {
    let path = captura_pausada_path();
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    /// Pasta de teste que some quando o teste termina (cada `cargo test` deixava uma em /tmp). Fica depois da trava
    /// do ambiente nas declarações, então é apagada ainda com a trava na mão.
    struct Pasta(PathBuf);
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl std::ops::Deref for Pasta {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }
    impl AsRef<std::ffi::OsStr> for Pasta {
        fn as_ref(&self) -> &std::ffi::OsStr {
            self.0.as_os_str()
        }
    }
    fn base() -> Pasta {
        let p = std::env::temp_dir().join(format!("a1-pausa-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("clippit")).unwrap();
        Pasta(p)
    }

    #[test]
    fn ausente() {
        let _g = crate::privacy::travar_env();
        let b = base();
        std::env::set_var("XDG_RUNTIME_DIR", &b);
        assert!(!captura_pausada_ativa());
    }

    #[test]
    fn vazio_ativa() {
        let _g = crate::privacy::travar_env();
        let b = base();
        std::env::set_var("XDG_RUNTIME_DIR", &b);
        escrever_pausa_indefinida().unwrap();
        assert!(captura_pausada_ativa());
        remover_pausa().unwrap();
        assert!(!captura_pausada_ativa());
    }

    #[test]
    fn futuro_e_expirado() {
        let _g = crate::privacy::travar_env();
        let b = base();
        std::env::set_var("XDG_RUNTIME_DIR", &b);
        let futuro = agora_ms() + 60_000;
        escrever_pausa_ate(futuro).unwrap();
        assert!(captura_pausada_ativa());
        escrever_pausa_ate(1).unwrap();
        assert!(!captura_pausada_ativa());
        assert!(!captura_pausada_path().exists());
    }
}
