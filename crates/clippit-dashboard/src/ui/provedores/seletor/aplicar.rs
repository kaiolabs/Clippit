//! O que mudaria ao gravar, o rótulo do botão principal e a dica visível (sem depender de GTK).

use super::agente::{Agente, CHAVE_ACESSO, CHAVE_MODO};
use super::tarefas::Tarefa;
use crate::ui::esforco::chave as chave_esforco;
use crate::ui::ia_ref::{referencia_nuvem, TAREFAS};

/// Leitura do conf para testes e para a janela (em produção usa `crate::ui::conf::get`).
pub type LeConf = dyn Fn(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decisao {
    pub rotulo: String,
    pub sensivel: bool,
    pub dica: String,
}

fn esforco_normalizado(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Uma tarefa marcada mudaria de modelo e/ou esforço?
pub fn tarefa_mudaria(
    tarefa: Tarefa,
    provedor: &str,
    modelo: &str,
    esforco_novo: Option<&str>,
    le: &LeConf,
    tem_menu_esforco: bool,
) -> bool {
    let alvo = referencia_nuvem(provedor, modelo);
    let hoje = le(tarefa.2).unwrap_or_default();
    if hoje.trim() != alvo {
        return true;
    }
    if !tem_menu_esforco {
        return false;
    }
    let guardado = esforco_normalizado(le(&chave_esforco(tarefa.0)));
    let novo = esforco_normalizado(esforco_novo.map(str::to_string));
    guardado != novo
}

pub fn agente_mudaria(agente: &Agente, acesso_novo: &str, modo_novo: &str, le: &LeConf) -> bool {
    let conf_acesso = le(CHAVE_ACESSO);
    let conf_modo = le(CHAVE_MODO);
    let hoje_acesso = conf_acesso.as_deref();
    let hoje_modo = conf_modo.as_deref();
    super::agente::normalizar_acesso(agente, hoje_acesso) != acesso_novo
        || super::agente::normalizar_modo(agente, hoje_modo) != modo_novo
}

#[allow(clippy::too_many_arguments)]
pub fn decisao(
    marcadas: &[Tarefa],
    provedor: &str,
    modelo: Option<&str>,
    esforco_novo: Option<&str>,
    tem_menu_esforco: bool,
    impedimento: Option<&str>,
    le: &LeConf,
    agente: Option<&Agente>,
    chat_marcado: bool,
    acesso_novo: Option<&str>,
    modo_novo: Option<&str>,
) -> Decisao {
    if let Some(motivo) = impedimento {
        return Decisao {
            rotulo: "Usar este modelo".to_string(),
            sensivel: false,
            dica: motivo.to_string(),
        };
    }
    if marcadas.is_empty() {
        return Decisao {
            rotulo: "Usar este modelo".to_string(),
            sensivel: false,
            dica: "Escolha pelo menos uma tarefa em \"Usar em\".".to_string(),
        };
    }
    let Some(modelo) = modelo else {
        return Decisao {
            rotulo: "Usar este modelo".to_string(),
            sensivel: false,
            dica: "Selecione um modelo na lista.".to_string(),
        };
    };

    let mut mudam = 0usize;
    for t in marcadas {
        if tarefa_mudaria(*t, provedor, modelo, esforco_novo, le, tem_menu_esforco) {
            mudam += 1;
        }
    }
    let mut agente_muda = false;
    if chat_marcado {
        if let (Some(ag), Some(ac), Some(md)) = (agente, acesso_novo, modo_novo) {
            agente_muda = agente_mudaria(ag, ac, md, le);
        }
    }

    let rotulo = if marcadas.len() == 1 {
        "Usar este modelo".to_string()
    } else {
        format!("Usar em {} tarefas", marcadas.len())
    };

    let sensivel = mudam > 0 || agente_muda;
    let dica = if sensivel {
        if agente_muda && mudam == 0 {
            "Vai gravar o acesso e o modo do agente.".to_string()
        } else if agente_muda {
            format!("Vai atualizar {} tarefa(s) e o acesso do agente.", mudam)
        } else if mudam == marcadas.len() {
            if marcadas.len() == 1 {
                "Vai gravar este modelo (e o esforço escolhido) para a tarefa marcada.".to_string()
            } else {
                format!("Vai gravar este modelo para as {mudam} tarefas marcadas.")
            }
        } else {
            format!(
                "Só {} de {} tarefas marcadas mudariam; as outras já usam isso.",
                mudam,
                marcadas.len()
            )
        }
    } else if marcadas.len() == 1 {
        "Esta tarefa já usa este modelo, com este nível de esforço.".to_string()
    } else {
        "Nenhuma tarefa marcada mudaria: todas já usam este modelo e este esforço.".to_string()
    };

    Decisao {
        rotulo,
        sensivel,
        dica,
    }
}

/// Nomes curtos das tarefas, na ordem do painel, que usam `provedor:modelo`.
pub fn tarefas_no_modelo(provedor: &str, modelo: &str, le: &LeConf) -> Vec<&'static str> {
    let alvo = referencia_nuvem(provedor, modelo);
    TAREFAS
        .iter()
        .filter(|(_, _, chave)| le(chave).as_deref().map(str::trim) == Some(alvo.as_str()))
        .map(|(_, nome, _)| *nome)
        .collect()
}

pub fn selo_lista(nomes: &[&str]) -> String {
    if nomes.is_empty() {
        return String::new();
    }
    if nomes.len() <= 2 {
        format!("Em uso: {}", nomes.join(", "))
    } else {
        format!("Em uso: {}, +{}", nomes[..2].join(", "), nomes.len() - 2)
    }
}

pub fn linha_detalhes_usado_em(nomes: &[&str]) -> Option<String> {
    if nomes.is_empty() {
        return None;
    }
    Some(format!("Usado em: {}", nomes.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn mapa(pares: &[(&str, &str)]) -> Box<LeConf> {
        let m: HashMap<String, String> = pares
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Box::new(move |chave: &str| m.get(chave).cloned())
    }

    #[test]
    fn botao_desligado_sem_tarefa_marcada() {
        let le = mapa(&[]);
        let d = decisao(
            &[],
            "groq",
            Some("m"),
            None,
            false,
            None,
            &*le,
            None,
            false,
            None,
            None,
        );
        assert!(!d.sensivel);
        assert!(d.dica.contains("pelo menos uma"));
    }

    #[test]
    fn mesmo_modelo_em_duas_tarefas_é_permitido() {
        let le = mapa(&[
            ("modelo_chat", "groq:llama"),
            ("modelo_acoes", "openai:gpt"),
        ]);
        let chat = TAREFAS[1];
        let acoes = TAREFAS[3];
        assert!(!tarefa_mudaria(chat, "groq", "llama", None, &*le, false));
        assert!(tarefa_mudaria(acoes, "groq", "llama", None, &*le, false));
        // marcar chat+acoes com groq:llama — chat não muda, acoes muda
        let d = decisao(
            &[chat, acoes],
            "groq",
            Some("llama"),
            None,
            false,
            None,
            &*le,
            None,
            false,
            None,
            None,
        );
        assert!(d.sensivel);
        assert_eq!(d.rotulo, "Usar em 2 tarefas");
    }

    #[test]
    fn selo_lista_resume_onde_esta_em_uso() {
        assert_eq!(
            selo_lista(&["Chat com a IA", "Ações no texto"]),
            "Em uso: Chat com a IA, Ações no texto"
        );
        assert_eq!(
            selo_lista(&["Corretor", "Chat com a IA", "Doutor"]),
            "Em uso: Corretor, Chat com a IA, +1"
        );
    }
}
