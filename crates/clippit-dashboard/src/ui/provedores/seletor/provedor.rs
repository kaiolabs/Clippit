//! Os provedores que o seletor oferece (o menu "Provedor") e o que impede de usar cada um.
//!
//! Funções puras sobre o JSON do `clippit-correct --provedores`.

use super::super::apresentacao::{estado_provedor_estatico, titulo_provedor, Tom};
use super::agente::{parse_agente_provedor, Agente};
use rust_i18n::t;
use serde_json::Value;
use std::collections::HashMap;

/// Um provedor do menu: o nome, o estado (o mesmo selo da página) e o que ele permite.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemProvedor {
    pub id: String,
    pub nome: String,
    pub estado: &'static str,
    pub tom: Tom,
    /// Fala com a internet (o consentimento da nuvem vale para ele).
    pub nuvem: bool,
    /// Responde depressa o bastante para o Corretor (as assinaturas, não).
    pub rapido: bool,
    pub agente: Option<Agente>,
    /// Nível padrão por tarefa quando nada é pedido (`chat`, `assistente`, …).
    pub esforco_padrao: HashMap<String, String>,
}

impl ItemProvedor {
    pub fn do_json(p: &Value) -> Option<ItemProvedor> {
        let id = p["id"].as_str().filter(|s| !s.is_empty())?;
        let (estado, tom) = estado_provedor_estatico(p);
        Some(ItemProvedor {
            id: id.to_string(),
            nome: titulo_provedor(p),
            estado,
            tom,
            nuvem: p["nuvem"].as_bool() != Some(false),
            rapido: p["capacidades"]["rapido"].as_bool() != Some(false),
            agente: parse_agente_provedor(p),
            esforco_padrao: parse_esforco_padrao(p),
        })
    }

    /// Provedor de assinatura com mapa de esforço padrão (menu "Automático (Baixo)" etc.).
    pub fn assinatura_esforco(&self) -> bool {
        self.agente.is_some() && !self.esforco_padrao.is_empty()
    }

    pub fn tem_agente(&self) -> bool {
        self.agente.is_some()
    }

    pub fn pronto(&self) -> bool {
        self.tom == Tom::Ok
    }

    /// O que falta para usar este provedor, ou `None` se já dá. A lista dele aparece mesmo assim (as
    /// sugestões do catálogo), mas o modelo só pode ser gravado quando ele está pronto.
    pub fn impedimento(&self) -> Option<String> {
        if self.pronto() {
            return None;
        }
        let sem_chave = t!("dash.nuvem.selo_sem_chave");
        let nao_instalado = t!("dash.nuvem.selo_nao_instalado");
        let falta_entrar = t!("dash.nuvem.selo_falta_entrar");
        let o_que_fazer = if self.estado == sem_chave.as_ref() {
            t!("dash.seletor.impedimento_sem_chave")
        } else if self.estado == nao_instalado.as_ref() {
            t!("dash.seletor.impedimento_nao_instalado")
        } else if self.estado == falta_entrar.as_ref() {
            t!("dash.seletor.impedimento_falta_entrar")
        } else {
            t!("dash.seletor.impedimento_generico")
        };
        Some(
            t!(
                "dash.seletor.impedimento_resumo",
                nome = self.nome,
                estado = self.estado,
                acao = o_que_fazer
            )
            .into_owned(),
        )
    }
}

fn parse_esforco_padrao(p: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(map) = p.get("esforco_padrao").and_then(|v| v.as_object()) else {
        return out;
    };
    for (k, v) in map {
        if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            out.insert(k.clone(), s.to_string());
        }
    }
    out
}

/// Os provedores do menu: os que já funcionam primeiro (os outros ficam logo abaixo, com o motivo no
/// selo), cada grupo na ordem do catálogo.
pub fn itens(dados: &Value) -> Vec<ItemProvedor> {
    let mut itens: Vec<ItemProvedor> = dados["provedores"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(ItemProvedor::do_json)
        .collect();
    itens.sort_by_key(|i| !i.pronto()); // estável: a ordem do catálogo se mantém dentro de cada grupo
    itens
}

/// Para o Corretor só servem os provedores que respondem em menos de 1 segundo: os de assinatura (Codex,
/// Claude Code) ficam de fora do menu, em vez de aparecerem e não poderem ser usados. Se nenhum for rápido,
/// a lista fica como está.
pub fn so_rapidos(itens: Vec<ItemProvedor>) -> Vec<ItemProvedor> {
    if !itens.iter().any(|i| i.rapido) {
        return itens;
    }
    itens.into_iter().filter(|i| i.rapido).collect()
}

/// O provedor que abre selecionado: o que a pessoa pediu (ou o do modelo que a tarefa usa hoje), se
/// estiver no menu. Sem preferência, o primeiro de nuvem que já funciona: abre direto numa lista que
/// existe, e não num servidor local que talvez nem esteja ligado. Depois, qualquer um que funcione.
pub fn indice_inicial(itens: &[ItemProvedor], preferido: Option<&str>) -> usize {
    preferido
        .and_then(|id| itens.iter().position(|i| i.id == id))
        .or_else(|| itens.iter().position(|i| i.pronto() && i.nuvem))
        .or_else(|| itens.iter().position(ItemProvedor::pronto))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROVEDORES: &str = include_str!("../../../../tests/fixtures/provedores.json");

    fn dados() -> Value {
        serde_json::from_str(PROVEDORES).unwrap()
    }

    #[test]
    fn os_que_funcionam_vem_primeiro_na_ordem_do_catalogo() {
        let ids: Vec<String> = itens(&dados()).into_iter().map(|i| i.id).collect();
        assert_eq!(
            ids,
            [
                "openai",
                "groq",
                "ollama",
                "cli-claude",
                "casa",
                "openrouter",
                "cli-codex"
            ]
        );
    }

    #[test]
    fn nome_estado_e_capacidades_como_na_pagina() {
        crate::ui::testes_i18n::com_idioma("pt", nome_estado_e_capacidades_como_na_pagina_corpo);
    }

    fn nome_estado_e_capacidades_como_na_pagina_corpo() {
        let todos = itens(&dados());
        let por_id = |id: &str| todos.iter().find(|i| i.id == id).unwrap().clone();
        let claude = por_id("cli-claude");
        assert_eq!(claude.nome, "Claude Code"); // sem o "(sua assinatura)" do catálogo
        assert_eq!((claude.estado, claude.pronto()), ("Pronto", true));
        assert!(!claude.rapido);
        let ollama = por_id("ollama");
        assert!(!ollama.nuvem); // nuvem: false = neste computador ou na rede da casa
        assert!(ollama.rapido);
        assert!(por_id("openai").nuvem);
        assert_eq!(por_id("openrouter").estado, "Sem chave");
        assert_eq!(por_id("cli-codex").estado, "Não instalado");
    }

    #[test]
    fn fixture_tem_cinco_tarefas_e_agente_nos_cli() {
        let d = dados();
        let tarefas = d["tarefas"].as_array().expect("tarefas");
        assert_eq!(tarefas.len(), 5);
        let ids: Vec<_> = tarefas.iter().filter_map(|t| t["id"].as_str()).collect();
        for id in ["corretor", "chat", "assistente", "acoes", "doutor"] {
            assert!(ids.contains(&id), "falta tarefa {id}");
        }
        for pid in ["cli-codex", "cli-claude"] {
            let p = d["provedores"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["id"] == pid))
                .unwrap_or_else(|| panic!("provedor {pid}"));
            let agente = p.get("agente").expect("agente");
            assert!(!agente["acessos"].as_array().unwrap().is_empty());
        }
    }

    #[test]
    fn provedor_sem_id_fica_de_fora() {
        let v = serde_json::json!({"provedores": [{"nome": "Sem id"}, {"id": "x", "nome": "X"}]});
        let ids: Vec<String> = itens(&v).into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["x"]);
        assert!(itens(&Value::Null).is_empty());
    }

    #[test]
    fn so_o_pronto_pode_receber_um_modelo() {
        crate::ui::testes_i18n::com_idioma("pt", so_o_pronto_pode_receber_um_modelo_corpo);
    }

    fn so_o_pronto_pode_receber_um_modelo_corpo() {
        let todos = itens(&dados());
        let por_id = |id: &str| todos.iter().find(|i| i.id == id).unwrap().clone();
        assert_eq!(por_id("openai").impedimento(), None);
        assert_eq!(por_id("ollama").impedimento(), None);
        assert_eq!(
            por_id("openrouter").impedimento().as_deref(),
            Some(
                "OpenRouter: Sem chave. Salve a chave de API em Nuvem e assinaturas para usar este provedor."
            )
        );
        let codex = por_id("cli-codex").impedimento().unwrap();
        assert!(
            codex.starts_with("Codex: Não instalado. Instale o programa"),
            "{codex}"
        );
    }

    #[test]
    fn para_o_corretor_so_os_rapidos() {
        let ids: Vec<String> = so_rapidos(itens(&dados()))
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert!(!ids.contains(&"cli-claude".to_string()));
        assert!(!ids.contains(&"cli-codex".to_string()));
        assert!(ids.contains(&"ollama".to_string()));
        // Sem nenhum rápido, a lista não fica vazia.
        let lentos = serde_json::json!({"provedores": [
            {"id": "cli-codex", "nome": "Codex", "capacidades": {"rapido": false}},
        ]});
        assert_eq!(so_rapidos(itens(&lentos)).len(), 1);
    }

    #[test]
    fn abre_no_provedor_pedido() {
        let todos = itens(&dados());
        assert_eq!(indice_inicial(&todos, Some("groq")), 1);
        // Mesmo um que ainda não funciona: quem pediu quer ver os modelos dele.
        assert_eq!(indice_inicial(&todos, Some("openrouter")), 5);
        // Provedor que sumiu do menu: cai na escolha automática.
        assert_eq!(indice_inicial(&todos, Some("fantasma")), 0);
        assert_eq!(indice_inicial(&[], Some("groq")), 0);
    }

    #[test]
    fn sem_pedido_abre_no_primeiro_de_nuvem_que_funciona() {
        let todos = itens(&dados());
        assert_eq!(todos[indice_inicial(&todos, None)].id, "openai");
        // O servidor local vem antes no menu, mas pode nem estar ligado: a nuvem pronta ganha.
        let v = serde_json::json!({"provedores": [
            {"id": "ollama", "nome": "Ollama", "nuvem": false, "precisa_chave": false},
            {"id": "groq", "nome": "Groq", "precisa_chave": true, "tem_chave": true},
        ]});
        let lista = itens(&v);
        assert_eq!(lista[indice_inicial(&lista, None)].id, "groq");
        // Só o local funciona: abre nele. Nada funciona: abre no primeiro do menu.
        let so_local = serde_json::json!({"provedores": [
            {"id": "openrouter", "nome": "OpenRouter", "precisa_chave": true, "tem_chave": false},
            {"id": "ollama", "nome": "Ollama", "nuvem": false, "precisa_chave": false},
        ]});
        let lista = itens(&so_local);
        assert_eq!(lista[indice_inicial(&lista, None)].id, "ollama");
        let nenhum = serde_json::json!({"provedores": [
            {"id": "openrouter", "nome": "OpenRouter", "precisa_chave": true, "tem_chave": false},
        ]});
        assert_eq!(indice_inicial(&itens(&nenhum), None), 0);
    }
}
