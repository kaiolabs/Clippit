//! Lógica pura do cofre (sem GTK): fases, validação, formatação e erros.

use anyhow::Error;
use chrono::{Local, TimeZone};
use clippit_ipc::{VaultFailure, VaultState};
use std::cell::Cell;
use std::rc::Rc;

/// Fase da interface conforme o estado do cofre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaseCofre {
    SemCofre,
    Travado,
    Aberto,
}

pub fn fase_de_estado(estado: &VaultState) -> FaseCofre {
    if !estado.exists {
        FaseCofre::SemCofre
    } else if estado.unlocked {
        FaseCofre::Aberto
    } else {
        FaseCofre::Travado
    }
}

const MIN_SENHA: usize = 8;

/// As mesmas regras do cofre (`clippit_core::vault::validar_senha`): o mínimo de caracteres, e não só espaços.
pub fn validar_senha_minima(senha: &str) -> bool {
    senha.chars().count() >= MIN_SENHA && !senha.trim().is_empty()
}

/// Contador de pedidos em andamento: cada pedido anota o número que recebeu ao sair, e só o mais recente pode
/// mexer na tela ao voltar. Sem isso uma resposta lenta chega depois de «Travar» (ou de outro recarregar) e
/// desenha um estado velho: o segredo revelado com o cofre já travado, a lista de quando estava aberto.
#[derive(Clone, Default)]
pub struct Geracao(Rc<Cell<u64>>);

impl Geracao {
    /// Começa um pedido novo: tudo o que estava em andamento deixa de valer.
    pub fn nova(&self) -> u64 {
        let n = self.0.get().wrapping_add(1);
        self.0.set(n);
        n
    }

    /// O pedido de número `g` ainda é o mais recente?
    pub fn vale(&self, g: u64) -> bool {
        self.0.get() == g
    }
}

/// Confirma criação/troca: mínimo 8 caracteres e igualdade das duas linhas.
pub fn validar_senha_par(senha: &str, confirmacao: &str) -> Result<(), &'static str> {
    if !validar_senha_minima(senha) {
        return Err("weak");
    }
    if senha != confirmacao {
        return Err("mismatch");
    }
    Ok(())
}

/// Data e hora no fuso da pessoa (o rótulo padrão também usa a hora local).
pub fn formatar_data_ms(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms) {
        chrono::LocalResult::Single(dt) => dt.format("%d/%m/%Y %H:%M").to_string(),
        _ => "—".into(),
    }
}

pub fn rotulo_origem(origem: &str) -> &'static str {
    match origem {
        "manual" => "manual",
        "historico" => "historico",
        "fixado" => "fixado",
        "importado" => "importado",
        _ => "outro",
    }
}

/// Identificador estável do motivo que o daemon envia (`secrets::motivo_de_segredo`).
pub fn rotulo_motivo(motivo: &str) -> Option<&'static str> {
    match motivo {
        "parece uma chave privada" => Some("privada"),
        "parece um número de cartão" => Some("cartao"),
        "parece uma chave da AWS" => Some("aws"),
        "parece um token do GitHub" => Some("github"),
        "parece uma chave de API" | "parece chave de API" => Some("api"),
        "parece um token do Slack" => Some("slack"),
        "parece uma chave de API do Google" => Some("google"),
        "parece um token JWT" => Some("jwt"),
        "parece uma chave de acesso" => Some("acesso"),
        "parece uma chave ou token" => Some("generico"),
        _ => None,
    }
}

/// Motivo traduzido para a tela; texto desconhecido fica como veio.
pub fn texto_motivo_exibicao(motivo: &str) -> String {
    let Some(id) = rotulo_motivo(motivo) else {
        return motivo.to_string();
    };
    let chave = match id {
        "privada" => rust_i18n::t!("dash.cofre.motivo_privada"),
        "cartao" => rust_i18n::t!("dash.cofre.motivo_cartao"),
        "aws" => rust_i18n::t!("dash.cofre.motivo_aws"),
        "github" => rust_i18n::t!("dash.cofre.motivo_github"),
        "api" => rust_i18n::t!("dash.cofre.motivo_api"),
        "slack" => rust_i18n::t!("dash.cofre.motivo_slack"),
        "google" => rust_i18n::t!("dash.cofre.motivo_google"),
        "jwt" => rust_i18n::t!("dash.cofre.motivo_jwt"),
        "acesso" => rust_i18n::t!("dash.cofre.motivo_acesso"),
        "generico" => rust_i18n::t!("dash.cofre.motivo_generico"),
        _ => return motivo.to_string(),
    };
    chave.into_owned()
}

/// Frase sobre auto-trava: minutos arredondados para cima ou «não trava sozinho».
pub fn texto_trava_restante(auto_lock_minutos: u32, locks_in_secs: Option<u64>) -> String {
    if auto_lock_minutos == 0 {
        return rust_i18n::t!("dash.cofre.trava_desligada").into_owned();
    }
    let Some(secs) = locks_in_secs else {
        return rust_i18n::t!("dash.cofre.trava_desligada").into_owned();
    };
    if secs < 60 {
        return rust_i18n::t!("dash.cofre.trava_menos_um_min").into_owned();
    }
    let mins = secs.div_ceil(60);
    if mins == 1 {
        rust_i18n::t!("dash.cofre.trava_em_um_min").into_owned()
    } else {
        rust_i18n::t!("dash.cofre.trava_em_varios_min", n = mins).into_owned()
    }
}

/// Texto curto do estado (usado em testes; a UI monta as frases via i18n).
#[cfg_attr(not(test), allow(dead_code))]
pub fn legenda_estado(estado: &VaultState) -> String {
    match fase_de_estado(estado) {
        FaseCofre::SemCofre => "sem_cofre".into(),
        FaseCofre::Travado => "travado".into(),
        FaseCofre::Aberto => {
            let n = estado.items.unwrap_or(0);
            let trava = estado
                .locks_in_secs
                .map(|s| format!("trava_em:{s}"))
                .unwrap_or_else(|| "trava_em:null".into());
            format!("aberto:{n}:{trava}")
        }
    }
}

pub fn mensagem_erro(err: &Error) -> String {
    if let Some(vf) = err.downcast_ref::<VaultFailure>() {
        return vf.message.clone();
    }
    let bruto = err.to_string();
    if bruto.contains("Failed to connect")
        || bruto.contains("Connection refused")
        || bruto.contains("clippit-daemon")
    {
        eprintln!("IPC cofre: {bruto}");
        return rust_i18n::t!("dash.cofre.erro_servico").into_owned();
    }
    bruto
}

/// Rótulo sugerido ao guardar texto novo (sem olhar o conteúdo).
pub fn rotulo_segredo_padrao() -> String {
    let quando = Local::now().format("%d/%m %H:%M").to_string();
    rust_i18n::t!("dash.cofre.rotulo_padrao", quando = quando).into_owned()
}

pub const CODIGO_SOURCE_NOT_REMOVED: &str = "source_not_removed";

/// Resultado do `clippit-cofre mover` (JSON de uma linha no stdout).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoMover {
    pub id: Option<String>,
    pub codigo_erro: Option<String>,
    pub mensagem: String,
}

/// Interpreta o retorno do `mover` para a interface (inclui parcial `source_not_removed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoMoverUi {
    Ok,
    Erro { mensagem: String },
    GuardadoSemApagarHistorico { mensagem: String },
}

pub fn resultado_mover_ui(r: &ResultadoMover) -> ResultadoMoverUi {
    if let Some(ref cod) = r.codigo_erro {
        if cod == CODIGO_SOURCE_NOT_REMOVED {
            let msg = if r.mensagem.is_empty() {
                "Guardei no cofre, mas não consegui apagar do histórico".to_string()
            } else {
                format!("{} — apague manualmente.", r.mensagem)
            };
            return ResultadoMoverUi::GuardadoSemApagarHistorico { mensagem: msg };
        }
        return ResultadoMoverUi::Erro {
            mensagem: r.mensagem.clone(),
        };
    }
    if r.id.is_some() {
        ResultadoMoverUi::Ok
    } else {
        ResultadoMoverUi::Erro {
            mensagem: r.mensagem.clone(),
        }
    }
}

/// Corta em `max` caracteres (nunca no meio de um caractere de vários bytes) e marca o corte com «…».
fn limitar_caracteres(texto: &str, max: usize) -> String {
    if texto.chars().count() <= max {
        return texto.to_string();
    }
    let mut cortado: String = texto.chars().take(max).collect();
    cortado.push('…');
    cortado
}

pub fn interpretar_saida_mover(stdout: &str, stderr: &str, status_ok: bool) -> ResultadoMover {
    let linha = stdout
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(stdout);
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(linha) {
        if let Some(erro) = v.get("erro") {
            let codigo = erro
                .get("codigo")
                .and_then(|c| c.as_str())
                .map(String::from);
            let mensagem = erro
                .get("mensagem")
                .and_then(|m| m.as_str())
                .unwrap_or("Erro ao mover.")
                .to_string();
            let id = erro.get("id").and_then(|i| i.as_str()).map(String::from);
            return ResultadoMover {
                id,
                codigo_erro: codigo,
                mensagem,
            };
        }
        if let Some(id) = v.get("id").and_then(|i| i.as_str()) {
            return ResultadoMover {
                id: Some(id.to_string()),
                codigo_erro: None,
                mensagem: String::new(),
            };
        }
    }
    if !status_ok {
        let msg = if stderr.trim().is_empty() {
            "Não consegui rodar clippit-cofre.".to_string()
        } else {
            limitar_caracteres(stderr.trim(), 200)
        };
        return ResultadoMover {
            id: None,
            codigo_erro: Some("io".into()),
            mensagem: msg,
        };
    }
    ResultadoMover {
        id: None,
        codigo_erro: Some("bad_request".into()),
        mensagem: "Resposta inesperada do clippit-cofre.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fase_respeita_existencia_e_destravado() {
        let sem = VaultState {
            exists: false,
            unlocked: false,
            items: None,
            auto_lock_minutes: 5,
            locks_in_secs: None,
        };
        assert_eq!(fase_de_estado(&sem), FaseCofre::SemCofre);
        let trav = VaultState {
            exists: true,
            unlocked: false,
            items: None,
            auto_lock_minutes: 5,
            locks_in_secs: None,
        };
        assert_eq!(fase_de_estado(&trav), FaseCofre::Travado);
        let aberto = VaultState {
            exists: true,
            unlocked: true,
            items: Some(2),
            auto_lock_minutes: 5,
            locks_in_secs: Some(120),
        };
        assert_eq!(fase_de_estado(&aberto), FaseCofre::Aberto);
    }

    #[test]
    fn senha_curta_e_confirmacao() {
        assert!(!validar_senha_minima("curta"));
        assert!(validar_senha_minima("12345678"));
        assert!(validar_senha_par("12345678", "12345678").is_ok());
        assert_eq!(validar_senha_par("1234", "1234"), Err("weak"));
        assert_eq!(validar_senha_par("12345678", "87654321"), Err("mismatch"));
    }

    #[test]
    fn senha_so_de_espacos_e_fraca_como_no_daemon() {
        // O daemon recusa (`weak_passphrase`) o que só tem espaços, mesmo com 8 caracteres: a tela diz o mesmo
        // na hora, sem esperar a resposta dele.
        assert!(!validar_senha_minima("        "));
        assert!(!validar_senha_minima("\t\t\t\t\t\t\t\t"));
        assert_eq!(validar_senha_par("        ", "        "), Err("weak"));
        // Espaço no meio ou nas pontas de uma senha de verdade continua valendo.
        assert!(validar_senha_minima("  senha 8  "));
        assert!(validar_senha_minima("a       b"));
    }

    #[test]
    fn so_o_pedido_mais_recente_vale() {
        let g = Geracao::default();
        let antigo = g.nova();
        assert!(g.vale(antigo));
        // Um segundo pedido (outro recarregar, travar, revelar de novo) invalida o primeiro, que ainda está em voo.
        let novo = g.nova();
        assert!(!g.vale(antigo));
        assert!(g.vale(novo));
        // As cópias compartilham o mesmo contador: é assim que os botões da página enxergam uns aos outros.
        let outra = g.clone();
        let depois = outra.nova();
        assert!(!g.vale(novo));
        assert!(g.vale(depois));
        // Dar a volta no contador não pode estourar.
        let ultimo = Geracao(Rc::new(Cell::new(u64::MAX)));
        let volta = ultimo.nova();
        assert_eq!(volta, 0);
        assert!(ultimo.vale(0));
    }

    #[test]
    fn legenda_resumido() {
        let aberto = VaultState {
            exists: true,
            unlocked: true,
            items: Some(3),
            auto_lock_minutes: 5,
            locks_in_secs: Some(90),
        };
        assert!(legenda_estado(&aberto).contains("aberto:3"));
    }

    #[test]
    fn mover_json_erro_e_sucesso() {
        let ok = r#"{"id":"x1","duplicado":false,"apagado_do_historico":true}"#;
        let r = interpretar_saida_mover(ok, "", true);
        assert_eq!(r.id.as_deref(), Some("x1"));
        assert!(r.codigo_erro.is_none());
        let err = r#"{"erro":{"codigo":"locked","mensagem":"Cofre travado."}}"#;
        let r = interpretar_saida_mover(err, "", true);
        assert_eq!(r.codigo_erro.as_deref(), Some("locked"));
        assert_eq!(r.mensagem, "Cofre travado.");
    }

    #[test]
    fn mover_source_not_removed_como_a_cli() {
        let json = r#"{"erro":{"codigo":"source_not_removed","mensagem":"Guardei no cofre, mas não consegui apagar do histórico","id":"i9"}}"#;
        let r = interpretar_saida_mover(json, "", true);
        assert_eq!(r.codigo_erro.as_deref(), Some(CODIGO_SOURCE_NOT_REMOVED));
        assert_eq!(r.id.as_deref(), Some("i9"));
        match resultado_mover_ui(&r) {
            ResultadoMoverUi::GuardadoSemApagarHistorico { mensagem } => {
                assert!(mensagem.contains("apagar"));
            }
            _ => panic!("esperava parcial"),
        }
    }

    #[test]
    fn erro_longo_com_acentos_nao_corta_no_meio_de_um_caractere() {
        // 199 bytes de ASCII + «ã» (2 bytes) cruza o byte 200: cortar por byte derrubaria o painel.
        let stderr = format!("{}ão e mais um pouco de texto", "a".repeat(199));
        let r = interpretar_saida_mover("", &stderr, false);
        assert_eq!(r.codigo_erro.as_deref(), Some("io"));
        assert_eq!(r.mensagem.chars().count(), 201);
        assert!(r.mensagem.ends_with('…'));
        let curto = interpretar_saida_mover("", "falhou", false);
        assert_eq!(curto.mensagem, "falhou");
        let vazio = interpretar_saida_mover("", "  ", false);
        assert_eq!(vazio.mensagem, "Não consegui rodar clippit-cofre.");
    }

    #[test]
    fn data_no_fuso_local() {
        use chrono::{Local, TimeZone};
        let ms = Local
            .with_ymd_and_hms(2026, 11, 30, 13, 45, 0)
            .single()
            .expect("data local válida")
            .timestamp_millis();
        assert_eq!(formatar_data_ms(ms), "30/11/2026 13:45");
        assert_eq!(formatar_data_ms(i64::MAX), "—");
    }

    #[test]
    fn motivo_traduzido_nos_dois_idiomas() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert!(texto_motivo_exibicao("parece uma chave de API").contains("API"));
            assert_eq!(
                texto_motivo_exibicao("parece chave de API"),
                texto_motivo_exibicao("parece uma chave de API")
            );
        });
        crate::ui::testes_i18n::com_idioma("en", || {
            let t = texto_motivo_exibicao("parece um token do GitHub");
            assert!(!t.contains("parece"));
            assert!(t.to_lowercase().contains("github"));
        });
        assert!(rotulo_motivo("texto aleatório").is_none());
    }

    #[test]
    fn trava_em_minutos_ou_desligada() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert!(texto_trava_restante(0, Some(300)).contains("Não"));
            assert!(texto_trava_restante(5, Some(45)).contains("1 min"));
            assert!(texto_trava_restante(5, Some(300)).contains("5 min"));
        });
        crate::ui::testes_i18n::com_idioma("en", || {
            assert!(texto_trava_restante(0, Some(90))
                .to_lowercase()
                .contains("won"));
        });
    }

    #[test]
    fn rotulo_padrao_nao_vazio() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert!(rotulo_segredo_padrao().starts_with("Segredo "));
        });
        crate::ui::testes_i18n::com_idioma("en", || {
            assert!(rotulo_segredo_padrao().starts_with("Secret "));
        });
    }
}
