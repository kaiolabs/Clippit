//! As tarefas que podem usar o modelo, o que cada uma usa hoje e os avisos de um modelo para uma tarefa.
//!
//! Funções puras: dá para testar sem abrir janela.

use super::modelo::Modelo;
use crate::ui::ia_ref::{parse_referencia_nuvem, rotulo_referencia_nuvem_com_esforco, TAREFAS};

/// `(id, nome, chave do corretor.conf)`, como em `ia_ref::TAREFAS`.
pub type Tarefa = (&'static str, &'static str, &'static str);

/// As tarefas que o provedor pode atender. O Corretor manda para o provedor tudo o que a pessoa digita
/// e precisa de resposta rápida: fica de fora quando a tela que abriu o seletor não o oferece, ou
/// quando o provedor é lento (as assinaturas).
pub fn disponiveis(oferecer_corretor: bool, provedor_rapido: bool) -> Vec<Tarefa> {
    TAREFAS
        .iter()
        .filter(|(id, _, _)| *id != "corretor" || (oferecer_corretor && provedor_rapido))
        .copied()
        .collect()
}

/// Qual tarefa abre selecionada: a que abriu o seletor, se ela existir na lista. Sem tarefa de origem
/// começa pelo chat: o Corretor manda tudo o que você digita ao provedor, e isso só deve acontecer se a
/// pessoa escolher.
pub fn inicial(tarefas: &[Tarefa], de_origem: Option<&str>) -> usize {
    let posicao = |alvo: &str| tarefas.iter().position(|(id, _, _)| *id == alvo);
    de_origem
        .and_then(posicao)
        .or_else(|| posicao("chat"))
        .unwrap_or(0)
}

/// O que a tarefa usa hoje (o valor dela no `corretor.conf`, e o esforço que ela guarda, se houver), para a
/// linha "Hoje:" do rodapé.
pub fn descrever_atual(valor: &str, esforco: Option<&str>) -> String {
    let valor = valor.trim();
    if valor.is_empty() {
        return "o modelo padrão do Clippit".to_string();
    }
    if parse_referencia_nuvem(valor).is_some() {
        return rotulo_referencia_nuvem_com_esforco(valor, esforco);
    }
    let arquivo = valor.rsplit('/').next().unwrap_or(valor);
    format!("modelo local {}", arquivo.trim_end_matches(".gguf"))
}

/// De qual provedor é o modelo que a tarefa usa hoje, e qual é, se for um modelo da nuvem.
pub fn em_uso(valor: &str) -> Option<(String, String)> {
    parse_referencia_nuvem(valor.trim()).map(|(p, m)| (p.to_string(), m.to_string()))
}

/// O que a pessoa precisa saber antes de usar este modelo nesta tarefa.
pub fn avisos(tarefa: &str, nuvem: bool, m: &Modelo) -> Vec<String> {
    let mut avisos = Vec::new();
    if tarefa == "corretor" && nuvem {
        avisos.push(
            "O Corretor envia ao provedor o que você digita em qualquer campo. Use só se aceitar isso."
                .to_string(),
        );
    }
    if tarefa == "chat" && m.tools == Some(false) {
        avisos.push(
            "O provedor diz que este modelo não aceita ferramentas. O chat usa ferramentas (janelas, arquivos, área de transferência) e pode dar erro com ele."
                .to_string(),
        );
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
    fn corretor_so_quando_a_tela_e_o_provedor_aceitam() {
        let todas = ["corretor", "chat", "assistente", "acoes", "doutor"];
        assert_eq!(ids(&disponiveis(true, true)), todas);
        assert_eq!(ids(&disponiveis(false, true)), todas[1..]);
        // Assinatura (lenta): sem Corretor, mesmo que a tela ofereça.
        assert_eq!(ids(&disponiveis(true, false)), todas[1..]);
    }

    #[test]
    fn abre_na_tarefa_de_origem_ou_no_chat() {
        let com = disponiveis(true, true);
        assert_eq!(com[inicial(&com, Some("acoes"))].0, "acoes");
        assert_eq!(com[inicial(&com, Some("corretor"))].0, "corretor");
        assert_eq!(com[inicial(&com, None)].0, "chat");
        assert_eq!(com[inicial(&com, Some("fantasma"))].0, "chat");
        // O Corretor saiu da lista (provedor lento): a tarefa de origem não existe mais, vai para o chat.
        let sem = disponiveis(true, false);
        assert_eq!(sem[inicial(&sem, Some("corretor"))].0, "chat");
        assert_eq!(inicial(&[], Some("chat")), 0);
    }

    #[test]
    fn o_que_a_tarefa_usa_hoje() {
        assert_eq!(descrever_atual("", None), "o modelo padrão do Clippit");
        assert_eq!(descrever_atual("  ", None), "o modelo padrão do Clippit");
        assert_eq!(
            descrever_atual("openrouter:meta-llama/llama-3.3-70b-instruct:free", None),
            "Nuvem · openrouter: meta-llama/llama-3.3-70b-instruct:free"
        );
        assert_eq!(
            descrever_atual("/home/ana/modelos/Qwen3.5-4B-Q4_K_M.gguf", None),
            "modelo local Qwen3.5-4B-Q4_K_M"
        );
        assert_eq!(descrever_atual("~/m/x.gguf", None), "modelo local x");
    }

    #[test]
    fn o_esforco_que_a_tarefa_usa_aparece_junto_do_modelo() {
        assert_eq!(
            descrever_atual("cli-claude:claude-opus-4-7", Some("xhigh")),
            "Nuvem · cli-claude: claude-opus-4-7 · esforço Extra alto"
        );
        assert_eq!(
            descrever_atual("cli-claude:opus", None),
            "Nuvem · cli-claude: opus"
        );
        // Modelo local ou padrão do Clippit não têm esforço, mesmo que sobre um valor guardado.
        assert_eq!(
            descrever_atual("~/m/x.gguf", Some("high")),
            "modelo local x"
        );
        assert_eq!(
            descrever_atual("", Some("high")),
            "o modelo padrão do Clippit"
        );
    }

    #[test]
    fn modelo_da_nuvem_em_uso() {
        assert_eq!(
            em_uso("openrouter:openai/gpt-4o-mini:free"),
            Some((
                "openrouter".to_string(),
                "openai/gpt-4o-mini:free".to_string()
            ))
        );
        assert_eq!(em_uso(""), None);
        assert_eq!(em_uso("/home/ana/m.gguf"), None);
    }

    #[test]
    fn avisos_de_cada_tarefa() {
        let comum = modelo(json!({"id": "a", "tools": true}));
        assert!(avisos("chat", true, &comum).is_empty());
        let corretor = avisos("corretor", true, &comum);
        assert_eq!(corretor.len(), 1);
        assert!(corretor[0].starts_with("O Corretor envia"));
        // Modelo no seu computador: o texto não sai daqui, nada a avisar.
        assert!(avisos("corretor", false, &comum).is_empty());

        let sem_tools = modelo(json!({"id": "b", "tools": false}));
        let chat = avisos("chat", true, &sem_tools);
        assert_eq!(chat.len(), 1);
        assert!(chat[0].contains("não aceita ferramentas"));
        // O corretor não usa ferramentas; e o provedor que não informa (null) não gera alarme.
        assert!(!avisos("corretor", false, &sem_tools)
            .iter()
            .any(|a| a.contains("ferramentas")));
        assert!(avisos("chat", true, &modelo(json!({"id": "c", "tools": null}))).is_empty());

        let gratis = modelo(json!({"id": "d", "gratis": true}));
        let a = avisos("acoes", true, &gratis);
        assert_eq!(a.len(), 1);
        assert!(a[0].starts_with("Modelos grátis"));
        assert!(avisos("acoes", false, &gratis).is_empty());
    }
}
