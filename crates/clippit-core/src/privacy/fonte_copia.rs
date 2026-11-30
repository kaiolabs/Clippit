//! Leitor do contrato C1: `$XDG_RUNTIME_DIR/clippit/fonte-copia.json`.

use serde::Deserialize;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_IDADE_MS: u64 = 3_000;

/// Evento de fonte da cópia (contrato C1).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct FonteCopia {
    pub seq: i64,
    pub sessao: String,
    pub ts_ms: u64,
    #[serde(default)]
    pub tipos: Vec<String>,
    #[serde(default)]
    pub sensivel: bool,
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub wm_class: String,
    #[serde(default)]
    pub titulo: String,
    #[serde(default, rename = "proprio")]
    pub proprio: bool,
}

fn agora_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn fonte_copia_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(dirs::runtime_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("clippit").join("fonte-copia.json")
}

/// Estado de consumo para não reaplicar o mesmo (`sessao`, `seq`) a uma cópia posterior.
///
/// Dentro de uma mesma rodada de leitura do clipboard (`nova_rodada`) o evento consumido continua
/// valendo: o texto e a imagem da MESMA cópia (ex.: imagem copiada de um navegador também traz texto)
/// precisam ver o mesmo evento, senão o segundo tipo escaparia da regra de app ignorado.
#[derive(Debug, Default, Clone)]
pub struct FonteCopiaLeitor {
    pub ultimo_consumido: Option<(String, i64)>,
    rodada: Option<Option<FonteCopia>>,
}

impl FonteCopiaLeitor {
    /// Começa uma nova rodada de leitura do clipboard: a próxima `ler_recente` consulta o arquivo de novo.
    pub fn nova_rodada(&mut self) {
        self.rodada = None;
    }

    pub fn ler_recente(&mut self) -> Option<FonteCopia> {
        if let Some(ja_lido) = &self.rodada {
            return ja_lido.clone();
        }
        let evento = self.consumir_arquivo();
        self.rodada = Some(evento.clone());
        evento
    }

    fn consumir_arquivo(&mut self) -> Option<FonteCopia> {
        let path = fonte_copia_path();
        let raw = std::fs::read_to_string(path).ok()?;
        let evento: FonteCopia = serde_json::from_str(&raw).ok()?;
        let now = agora_ms();
        if now.saturating_sub(evento.ts_ms) > MAX_IDADE_MS {
            return None;
        }
        if self
            .ultimo_consumido
            .as_ref()
            .is_some_and(|(s, q)| s == &evento.sessao && *q == evento.seq)
        {
            return None;
        }
        self.ultimo_consumido = Some((evento.sessao.clone(), evento.seq));
        Some(evento)
    }
}

/// Lê o evento mais recente ainda válido, sem marcar como consumido (útil em testes).
pub fn ler_fonte_recente() -> Option<FonteCopia> {
    let path = fonte_copia_path();
    let raw = std::fs::read_to_string(path).ok()?;
    let evento: FonteCopia = serde_json::from_str(&raw).ok()?;
    let now = agora_ms();
    if now.saturating_sub(evento.ts_ms) > MAX_IDADE_MS {
        return None;
    }
    Some(evento)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn test_runtime() -> PathBuf {
        let p = std::env::temp_dir().join(format!("a1-fonte-copia-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("clippit")).unwrap();
        p
    }

    #[test]
    fn parse_e_frescor() {
        let _g = crate::privacy::travar_env();
        let base = test_runtime();
        std::env::set_var("XDG_RUNTIME_DIR", &base);
        let now = agora_ms();
        let json = format!(
            r#"{{"seq":1,"sessao":"s1","ts_ms":{now},"sensivel":true,"app_id":"org.keepassxc.KeePassXC","wm_class":"keepassxc","proprio":false}}"#
        );
        fs::write(base.join("clippit/fonte-copia.json"), json).unwrap();
        let f = ler_fonte_recente().unwrap();
        assert!(f.sensivel);
        assert_eq!(f.app_id, "org.keepassxc.KeePassXC");
    }

    #[test]
    fn consumo_sessao_seq() {
        let _g = crate::privacy::travar_env();
        let base = test_runtime();
        std::env::set_var("XDG_RUNTIME_DIR", &base);
        let now = agora_ms();
        let json = format!(r#"{{"seq":5,"sessao":"abc","ts_ms":{now},"proprio":false}}"#);
        fs::write(base.join("clippit/fonte-copia.json"), json).unwrap();
        let mut leitor = FonteCopiaLeitor::default();
        assert!(leitor.ler_recente().is_some());
        // rodada seguinte do monitor: o mesmo (sessao, seq) não vale para outra cópia
        leitor.nova_rodada();
        assert!(leitor.ler_recente().is_none());
    }

    #[test]
    fn mesma_rodada_ve_o_mesmo_evento() {
        let _g = crate::privacy::travar_env();
        let base = test_runtime();
        std::env::set_var("XDG_RUNTIME_DIR", &base);
        let now = agora_ms();
        let json = format!(
            r#"{{"seq":9,"sessao":"r","ts_ms":{now},"app_id":"org.keepassxc.KeePassXC","proprio":false}}"#
        );
        fs::write(base.join("clippit/fonte-copia.json"), json).unwrap();
        let mut leitor = FonteCopiaLeitor::default();
        leitor.nova_rodada();
        // texto e imagem da mesma cópia: os dois enxergam o evento
        assert!(leitor.ler_recente().is_some());
        assert!(leitor.ler_recente().is_some());
        // próxima rodada: o evento já foi consumido, não vale para outra cópia
        leitor.nova_rodada();
        assert!(leitor.ler_recente().is_none());
    }

    #[test]
    fn expirado() {
        let _g = crate::privacy::travar_env();
        let base = test_runtime();
        std::env::set_var("XDG_RUNTIME_DIR", &base);
        let json = r#"{"seq":1,"sessao":"s","ts_ms":1000,"proprio":false}"#;
        fs::write(base.join("clippit/fonte-copia.json"), json).unwrap();
        assert!(ler_fonte_recente().is_none());
    }
}
