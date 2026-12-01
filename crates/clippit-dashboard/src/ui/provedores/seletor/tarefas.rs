//! As tarefas que podem usar o modelo, o que cada uma usa hoje e os avisos de um modelo para uma tarefa.
//!
//! Funções puras: dá para testar sem abrir janela.

use super::modelo::Modelo;
use crate::ui::ia_ref::{nome_tarefa, parse_referencia_nuvem, rotulo_curto_nuvem, TAREFAS};

/// `(id, chave do corretor.conf)`; o nome vem de `nome_tarefa`.
pub type Tarefa = (&'static str, &'static str);

pub fn nome(tarefa: Tarefa) -> String {
    nome_tarefa(tarefa.0)
}

pub const MOTIVO_CORRETOR_LENTO: &str =
    "Assinaturas são lentas demais para corrigir enquanto você digita.";

/// Cada tarefa oferecida no menu "Usar em": ligada ou cinza, com motivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinhaTarefa {
    pub tarefa: Tarefa,
    pub habilitada: bool,
    pub motivo: Option<&'static str>,
}

/// Lista completa: o Corretor aparece sempre; em provedor lento fica insensível com o motivo.
pub fn linhas(oferecer_corretor: bool, provedor_rapido: bool) -> Vec<LinhaTarefa> {
    TAREFAS
        .iter()
        .filter(|(id, _)| *id != "corretor" || oferecer_corretor)
        .map(|t| {
            if t.0 == "corretor" && !provedor_rapido {
                LinhaTarefa {
                    tarefa: *t,
                    habilitada: false,
                    motivo: Some(MOTIVO_CORRETOR_LENTO),
                }
            } else {
                LinhaTarefa {
                    tarefa: *t,
                    habilitada: true,
                    motivo: None,
                }
            }
        })
        .collect()
}

/// Só as tarefas que o checkbox pode ligar (usado nos testes e em lógica pura).
#[cfg(test)]
pub fn disponiveis(oferecer_corretor: bool, provedor_rapido: bool) -> Vec<Tarefa> {
    linhas(oferecer_corretor, provedor_rapido)
        .into_iter()
        .filter(|l| l.habilitada)
        .map(|l| l.tarefa)
        .collect()
}

/// Ids marcados ao abrir: a tarefa de origem, ou chat se sumiu da lista (Corretor desabilitado não marca).
pub fn selecao_inicial(linhas: &[LinhaTarefa], de_origem: Option<&str>) -> Vec<&'static str> {
    let posicao = |alvo: &str| linhas.iter().position(|l| l.tarefa.0 == alvo);
    let escolhida = de_origem
        .and_then(posicao)
        .or_else(|| posicao("chat"))
        .unwrap_or(0);
    let linha = &linhas[escolhida];
    if linha.habilitada {
        vec![linha.tarefa.0]
    } else {
        linhas
            .iter()
            .find(|l| l.habilitada)
            .map(|l| vec![l.tarefa.0])
            .unwrap_or_default()
    }
}

#[cfg(test)]
pub fn inicial(tarefas: &[Tarefa], de_origem: Option<&str>) -> usize {
    let posicao = |alvo: &str| tarefas.iter().position(|(id, _)| *id == alvo);
    de_origem
        .and_then(posicao)
        .or_else(|| posicao("chat"))
        .unwrap_or(0)
}

/// O que a tarefa usa hoje (valor + esforço), no mesmo texto da página Modelos de IA.
pub fn descrever_atual(valor: &str, esforco: Option<&str>) -> String {
    let valor = valor.trim();
    if valor.is_empty() {
        return "Padrão (IA no computador)".to_string();
    }
    if parse_referencia_nuvem(valor).is_some() {
        return rotulo_curto_nuvem(valor, esforco);
    }
    let arquivo = valor.rsplit('/').next().unwrap_or(valor);
    format!("modelo local {}", arquivo.trim_end_matches(".gguf"))
}

/// A linha sob o nome da tarefa no menu "Usar em": o que ela usa hoje. O nome já está no checkbox.
pub fn linha_usar_em(valor: &str, esforco: Option<&str>) -> String {
    format!("Hoje: {}", descrever_atual(valor, esforco))
}

/// De qual provedor é o modelo que a tarefa usa hoje, e qual é, se for um modelo da nuvem.
pub fn em_uso(valor: &str) -> Option<(String, String)> {
    parse_referencia_nuvem(valor.trim()).map(|(p, m)| (p.to_string(), m.to_string()))
}

/// O que a pessoa precisa saber antes de usar este modelo nesta tarefa.
pub fn avisos(tarefa: &str, nuvem: bool, m: &Modelo, provedor_com_agente: bool) -> Vec<String> {
    let mut avisos = Vec::new();
    if tarefa == "corretor" && nuvem {
        avisos.push(
            "O Corretor envia ao provedor o que você digita em qualquer campo. Use só se aceitar isso."
                .to_string(),
        );
    }
    if tarefa == "chat" {
        if provedor_com_agente {
            avisos.push("Usa as ferramentas do próprio programa neste computador.".to_string());
        } else if m.tools == Some(false) {
            avisos.push(
                "O provedor diz que este modelo não aceita ferramentas. O chat usa ferramentas (janelas, arquivos, área de transferência) e pode dar erro com ele."
                    .to_string(),
            );
        }
    }
    if m.gratis && nuvem {
        avisos.push(
            "Modelos grátis costumam ter limite de pedidos, e alguns provedores guardam o que você envia."
                .to_string(),
        );
    }
    avisos
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn modelo(v: serde_json::Value) -> Modelo {
        Modelo::do_json(&v, 0).unwrap()
    }

    fn ids(tarefas: &[Tarefa]) -> Vec<&'static str> {
        tarefas.iter().map(|t| t.0).collect()
    }

    #[test]
    fn corretor_visivel_mas_desligado_em_provedor_lento() {
        let todas = ["corretor", "chat", "assistente", "acoes", "doutor"];
        assert_eq!(ids(&disponiveis(true, true)), todas);
        let linhas_lento = linhas(true, false);
        assert_eq!(linhas_lento.len(), todas.len());
        assert!(!linhas_lento[0].habilitada);
        assert_eq!(linhas_lento[0].motivo, Some(MOTIVO_CORRETOR_LENTO));
        assert_eq!(ids(&disponiveis(true, false)), &todas[1..]);
    }

    #[test]
    fn selecao_inicial_respeita_origem_ou_chat() {
        let com = linhas(true, true);
        assert_eq!(selecao_inicial(&com, Some("acoes")), ["acoes"]);
        assert_eq!(selecao_inicial(&com, None), ["chat"]);
        let lento = linhas(true, false);
        assert_eq!(selecao_inicial(&lento, Some("corretor")), ["chat"]);
    }

    #[test]
    fn abre_na_tarefa_de_origem_ou_no_chat() {
        let com = disponiveis(true, true);
        assert_eq!(com[inicial(&com, Some("acoes"))].0, "acoes");
        assert_eq!(com[inicial(&com, None)].0, "chat");
    }

    #[test]
    fn o_que_a_tarefa_usa_hoje() {
        crate::ui::testes_i18n::com_idioma("pt", || o_que_a_tarefa_usa_hoje_corpo());
    }

    fn o_que_a_tarefa_usa_hoje_corpo() {
        assert_eq!(descrever_atual("", None), "Padrão (IA no computador)");
        assert_eq!(
            descrever_atual("cli-codex:gpt-6-luna", Some("low")),
            "Codex · gpt-6-luna · esforço Baixo"
        );
        assert_eq!(
            descrever_atual("/home/ana/modelos/qwen.gguf", None),
            "modelo local qwen"
        );
        // A linha do menu não repete o nome da tarefa (ele já está no checkbox).
        assert_eq!(
            linha_usar_em("cli-claude:padrao", Some("high")),
            "Hoje: Claude Code · modelo padrão · esforço Alto"
        );
    }

    #[test]
    fn avisos_de_cada_tarefa() {
        let comum = modelo(json!({"id": "a", "tools": true}));
        assert!(avisos("chat", true, &comum, false).is_empty());
        let agente = avisos("chat", true, &comum, true);
        assert_eq!(agente.len(), 1);
        assert!(agente[0].contains("próprio programa"));

        let sem_tools = modelo(json!({"id": "b", "tools": false}));
        let chat = avisos("chat", true, &sem_tools, false);
        assert_eq!(chat.len(), 1);
        assert!(chat[0].contains("não aceita ferramentas"));
        assert!(avisos("chat", true, &sem_tools, true)
            .iter()
            .all(|a| !a.contains("não aceita ferramentas")));
    }
}
