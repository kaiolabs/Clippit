//! Leitor do contrato C1: `$XDG_RUNTIME_DIR/clippit/fonte-copia.json`.

use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_IDADE_MS: u64 = 3_000;

/// Tamanho máximo do `fonte-copia.json`. O evento de verdade tem uns 300 bytes; o limite só existe para que
/// um arquivo gigante (erro de outro programa, disco cheio de lixo) não seja lido inteiro a cada ~80 ms.
pub const MAX_BYTES_ARQUIVO: u64 = 64 * 1024;

/// Lê o arquivo do evento recusando o que passa de `MAX_BYTES_ARQUIVO` (sem carregá-lo na memória).
fn ler_texto_limitado(caminho: &Path) -> Option<String> {
    let arquivo = std::fs::File::open(caminho).ok()?;
    let mut texto = String::new();
    arquivo
        .take(MAX_BYTES_ARQUIVO + 1)
        .read_to_string(&mut texto)
        .ok()?;
    (texto.len() as u64 <= MAX_BYTES_ARQUIVO).then_some(texto)
}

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
    /// A cópia saiu do cofre do histórico (a extensão copiou um segredo guardado): o daemon nunca grava.
    #[serde(default)]
    pub segredo: bool,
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
    /// Leitor com a rodada já preenchida por `evento`, sem ler o arquivo (testes de outras crates).
    #[doc(hidden)]
    pub fn com_evento(evento: Option<FonteCopia>) -> Self {
        Self {
            ultimo_consumido: None,
            rodada: Some(evento),
        }
    }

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
        let raw = ler_texto_limitado(&fonte_copia_path())?;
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
    let raw = ler_texto_limitado(&fonte_copia_path())?;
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
    fn test_runtime() -> Pasta {
        let p = std::env::temp_dir().join(format!("a1-fonte-copia-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("clippit")).unwrap();
        Pasta(p)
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
    fn campo_segredo_vem_do_json_e_o_padrao_e_falso() {
        let com: FonteCopia =
            serde_json::from_str(r#"{"seq":1,"sessao":"s","ts_ms":1,"segredo":true}"#).unwrap();
        assert!(com.segredo);
        // Evento de uma extensão antiga (sem o campo): não é segredo.
        let sem: FonteCopia = serde_json::from_str(r#"{"seq":1,"sessao":"s","ts_ms":1}"#).unwrap();
        assert!(!sem.segredo);
    }

    #[test]
    fn leitor_pre_carregado_entrega_o_evento_sem_ler_arquivo() {
        let ev: FonteCopia =
            serde_json::from_str(r#"{"seq":3,"sessao":"x","ts_ms":1,"segredo":true}"#).unwrap();
        let mut leitor = FonteCopiaLeitor::com_evento(Some(ev.clone()));
        assert_eq!(leitor.ler_recente(), Some(ev));
        let mut vazio = FonteCopiaLeitor::com_evento(None);
        assert!(vazio.ler_recente().is_none());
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

    /// Um evento válido e fresco, preenchido com espaços até `tamanho` bytes (o JSON continua válido).
    fn evento_com_tamanho(tamanho: usize) -> String {
        let base = format!(
            r#"{{"seq":3,"sessao":"grande","ts_ms":{},"proprio":false}}"#,
            agora_ms()
        );
        assert!(tamanho >= base.len());
        format!("{base}{}", " ".repeat(tamanho - base.len()))
    }

    #[test]
    fn arquivo_maior_que_o_limite_e_ignorado() {
        let _g = crate::privacy::travar_env();
        let base = test_runtime();
        std::env::set_var("XDG_RUNTIME_DIR", &base);
        let caminho = base.join("clippit/fonte-copia.json");

        // Exatamente no limite ainda vale…
        fs::write(&caminho, evento_com_tamanho(MAX_BYTES_ARQUIVO as usize)).unwrap();
        assert!(ler_fonte_recente().is_some());

        // …um byte a mais e o arquivo é recusado, pelos dois caminhos de leitura.
        fs::write(&caminho, evento_com_tamanho(MAX_BYTES_ARQUIVO as usize + 1)).unwrap();
        assert!(ler_fonte_recente().is_none());
        let mut leitor = FonteCopiaLeitor::default();
        assert!(leitor.ler_recente().is_none());
        assert!(
            leitor.ultimo_consumido.is_none(),
            "evento recusado não pode ser dado como consumido"
        );
    }
}
