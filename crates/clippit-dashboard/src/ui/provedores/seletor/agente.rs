//! Provedores com agente (Codex, Claude Code): níveis de acesso e modo conversa|terminal.
//!
//! Funções puras sobre o bloco `agente` do JSON e sobre o `corretor.conf`.

use rust_i18n::t;
use serde_json::Value;

pub const CHAVE_ACESSO: &str = "acesso_chat";
pub const CHAVE_MODO: &str = "modo_chat";
pub const CHAVE_AGENTE_COMPLETO: &str = "agente_completo";

pub const MODO_CONVERSA: &str = "conversa";
pub const MODO_TERMINAL: &str = "terminal";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acesso {
    pub id: String,
    pub nome: String,
    pub descricao: String,
    pub risco: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agente {
    pub formato: String,
    pub acessos: Vec<Acesso>,
    pub padrao: String,
    pub terminal: bool,
}

pub fn parse_agente(v: &Value) -> Option<Agente> {
    let bloco = v.as_object()?;
    let acessos: Vec<Acesso> = bloco
        .get("acessos")?
        .as_array()?
        .iter()
        .filter_map(|a| {
            let id = a["id"].as_str()?.to_string();
            Some(Acesso {
                id: id.clone(),
                nome: a["nome"].as_str().unwrap_or(&id).to_string(),
                descricao: a["descricao"].as_str().unwrap_or("").to_string(),
                risco: a["risco"].as_bool() == Some(true),
            })
        })
        .collect();
    if acessos.is_empty() {
        return None;
    }
    let padrao = bloco
        .get("padrao")
        .and_then(|p| p.as_str())
        .unwrap_or("perguntar")
        .to_string();
    Some(Agente {
        formato: bloco
            .get("formato")
            .and_then(|f| f.as_str())
            .unwrap_or("")
            .to_string(),
        acessos,
        padrao,
        terminal: bloco.get("terminal").and_then(|t| t.as_bool()) == Some(true),
    })
}

pub fn parse_agente_provedor(p: &Value) -> Option<Agente> {
    p.get("agente").and_then(parse_agente)
}

/// Valor do conf ajustado ao que o provedor oferece; ausente ou inválido → `padrao` do provedor.
pub fn normalizar_acesso(agente: &Agente, conf: Option<&str>) -> String {
    let escolhido = conf.map(str::trim).filter(|s| !s.is_empty());
    if let Some(id) = escolhido {
        if agente.acessos.iter().any(|a| a.id == id) {
            return id.to_string();
        }
    }
    if agente.acessos.iter().any(|a| a.id == agente.padrao) {
        return agente.padrao.clone();
    }
    agente
        .acessos
        .first()
        .map(|a| a.id.clone())
        .unwrap_or_else(|| "perguntar".to_string())
}

/// `conversa` ou `terminal`; inválido ou indisponível → conversa.
pub fn normalizar_modo(agente: &Agente, conf: Option<&str>) -> String {
    let escolhido = conf.map(str::trim).filter(|s| !s.is_empty());
    match escolhido {
        Some(MODO_TERMINAL) if agente.terminal => MODO_TERMINAL.to_string(),
        _ => MODO_CONVERSA.to_string(),
    }
}

#[allow(dead_code)]
pub fn rotulo_acesso(agente: &Agente, id: &str) -> String {
    agente
        .acessos
        .iter()
        .find(|a| a.id == id)
        .map(|a| a.nome.clone())
        .unwrap_or_else(|| id.to_string())
}

pub fn rotulo_acesso_id(id: &str) -> String {
    match id {
        "perguntar" => t!("dash.seletor.acesso_perguntar").into_owned(),
        "leitura" => t!("dash.seletor.acesso_leitura").into_owned(),
        "edicoes" => t!("dash.seletor.acesso_edicoes").into_owned(),
        "automatico" => t!("dash.seletor.acesso_automatico").into_owned(),
        "total" => t!("dash.seletor.acesso_total").into_owned(),
        other => other.to_string(),
    }
}

pub fn descricao_acesso_id(id: &str) -> String {
    match id {
        "perguntar" => t!("dash.seletor.acesso_perguntar_desc").into_owned(),
        "leitura" => t!("dash.seletor.acesso_leitura_desc").into_owned(),
        "edicoes" => t!("dash.seletor.acesso_edicoes_desc").into_owned(),
        "automatico" => t!("dash.seletor.acesso_automatico_desc").into_owned(),
        "total" => t!("dash.seletor.acesso_total_desc").into_owned(),
        other => other.to_string(),
    }
}

pub fn rotulo_modo_curto(modo: &str) -> String {
    if modo == MODO_TERMINAL {
        t!("dash.seletor.modo_terminal").into_owned()
    } else {
        t!("dash.seletor.modo_conversa").into_owned()
    }
}

#[allow(dead_code)]
pub fn resumo_acesso_modo(agente: &Agente, acesso: &str, modo: &str) -> String {
    format!(
        "{} · {}",
        rotulo_acesso(agente, acesso),
        rotulo_modo_curto(modo)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::provedores::seletor::agente_ui::ACESSO_INICIAL;

    const FIXTURE: &str = include_str!("../../../../tests/fixtures/provedores.json");

    fn agente_codex() -> Agente {
        let dados: Value = serde_json::from_str(FIXTURE).unwrap();
        let p = dados["provedores"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "cli-codex")
            .unwrap();
        parse_agente_provedor(p).unwrap()
    }

    fn agente_claude() -> Agente {
        let dados: Value = serde_json::from_str(FIXTURE).unwrap();
        let p = dados["provedores"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "cli-claude")
            .unwrap();
        parse_agente_provedor(p).unwrap()
    }

    #[test]
    fn parse_do_fixture_tem_acessos_e_terminal() {
        let codex = agente_codex();
        assert_eq!(codex.formato, "codex-app-server");
        assert!(codex.terminal);
        assert_eq!(codex.padrao, "perguntar");
        let ids: Vec<_> = codex.acessos.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            ids,
            ["perguntar", "leitura", "automatico", "total"],
            "{ids:?}"
        );
        assert!(codex.acessos.iter().any(|a| a.id == "total" && a.risco));

        let claude = agente_claude();
        let ids_c: Vec<_> = claude.acessos.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            ids_c,
            ["perguntar", "leitura", "edicoes", "automatico", "total"],
            "{ids_c:?}"
        );
    }

    #[test]
    fn acesso_invalido_volta_ao_padrao() {
        let a = agente_codex();
        assert_eq!(normalizar_acesso(&a, None), "perguntar");
        assert_eq!(normalizar_acesso(&a, Some("")), "perguntar");
        assert_eq!(normalizar_acesso(&a, Some("fantasma")), "perguntar");
        assert_eq!(normalizar_acesso(&a, Some("leitura")), "leitura");
    }

    #[test]
    fn modo_terminal_só_se_o_provedor_permite() {
        let a = agente_codex();
        assert_eq!(normalizar_modo(&a, Some("terminal")), "terminal");
        assert_eq!(normalizar_modo(&a, None), "conversa");
        assert_eq!(normalizar_modo(&a, Some("conversa")), "conversa");
    }

    #[test]
    fn resumo_curto_para_a_pagina_modelos() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            let a = agente_claude();
            assert_eq!(
                resumo_acesso_modo(&a, "perguntar", MODO_CONVERSA),
                "Pedir aprovação · Conversa no Clippit"
            );
        });
    }

    #[test]
    fn acesso_inicial_antes_de_definir_nao_e_conversa() {
        assert_ne!(ACESSO_INICIAL, MODO_CONVERSA);
        assert_eq!(ACESSO_INICIAL, "perguntar");
    }
}
