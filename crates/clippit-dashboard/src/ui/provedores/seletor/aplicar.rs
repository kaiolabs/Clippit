//! O que mudaria ao gravar, o rótulo do botão principal e a dica visível (sem depender de GTK).

use super::agente::{Agente, CHAVE_ACESSO, CHAVE_AGENTE_COMPLETO, CHAVE_MODO};
use super::tarefas::Tarefa;
use crate::ui::esforco::chave as chave_esforco;
use crate::ui::ia_ref::{referencia_nuvem, TAREFAS};

/// Leitura do conf para testes e para a janela (em produção usa `crate::ui::conf::get`).
pub type LeConf = dyn Fn(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decisao {
    pub rotulo: String,
    pub sensivel: bool,
    /// A linha ao lado do botão: o que vai acontecer ou por que ele está desligado. Curta, para caber.
    pub dica: String,
    /// O que mais vale saber, no balão da dica (vazio quando a dica já diz tudo).
    pub explicacao: String,
}

fn esforco_normalizado(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn modelo_mudaria(tarefa: Tarefa, provedor: &str, modelo: &str, le: &LeConf) -> bool {
    let alvo = referencia_nuvem(provedor, modelo);
    le(tarefa.1).unwrap_or_default().trim() != alvo
}

fn esforco_mudaria(
    tarefa: Tarefa,
    esforco_novo: Option<&str>,
    le: &LeConf,
    tem_menu_esforco: bool,
) -> bool {
    if !tem_menu_esforco {
        return false;
    }
    let guardado = esforco_normalizado(le(&chave_esforco(tarefa.0)));
    let novo = esforco_normalizado(esforco_novo.map(str::to_string));
    guardado != novo
}

/// Uma tarefa marcada mudaria de modelo e/ou esforço (para o botão e a dica)?
///
/// O nível de esforço do menu vale para **cada** tarefa marcada, inclusive as que já usam este
/// `provedor:modelo`: é assim que o mesmo modelo fica com níveis diferentes em tarefas diferentes (marque
/// as tarefas, escolha o nível, grave; depois as outras com outro nível).
pub fn tarefa_mudaria(
    tarefa: Tarefa,
    provedor: &str,
    modelo: &str,
    esforco_novo: Option<&str>,
    le: &LeConf,
    tem_menu_esforco: bool,
) -> bool {
    modelo_mudaria(tarefa, provedor, modelo, le)
        || esforco_mudaria(tarefa, esforco_novo, le, tem_menu_esforco)
}

/// Pares `chave = valor` a gravar no `corretor.conf` (mesma regra de esforço que `tarefa_mudaria`).
pub fn pares_gravacao(
    marcadas: &[Tarefa],
    provedor: &str,
    modelo: &str,
    esforco_novo: Option<&str>,
    le: &LeConf,
    tem_menu_esforco: bool,
    provedor_rapido: bool,
) -> Vec<(String, String)> {
    let alvo = referencia_nuvem(provedor, modelo);
    let mut out = Vec::new();
    for tarefa in marcadas {
        if tarefa.0 == "corretor" && !provedor_rapido {
            continue;
        }
        let muda_modelo = modelo_mudaria(*tarefa, provedor, modelo, le);
        let muda_esforco = esforco_mudaria(*tarefa, esforco_novo, le, tem_menu_esforco);
        if !(muda_modelo || muda_esforco) {
            continue;
        }
        if muda_modelo {
            out.push((tarefa.1.to_string(), alvo.clone()));
        }
        if tem_menu_esforco {
            let chave = chave_esforco(tarefa.0);
            match esforco_normalizado(esforco_novo.map(str::to_string)) {
                Some(n) => out.push((chave, n)),
                None if le(&chave).is_some_and(|v| !v.trim().is_empty()) => {
                    out.push((chave, String::new()))
                }
                _ => {}
            }
        }
    }
    out
}

pub fn agente_mudaria(agente: &Agente, acesso_novo: &str, modo_novo: &str, le: &LeConf) -> bool {
    let conf_acesso = le(CHAVE_ACESSO);
    let conf_modo = le(CHAVE_MODO);
    let hoje_acesso = conf_acesso.as_deref();
    let hoje_modo = conf_modo.as_deref();
    super::agente::normalizar_acesso(agente, hoje_acesso) != acesso_novo
        || super::agente::normalizar_modo(agente, hoje_modo) != modo_novo
}

pub fn agente_completo_mudaria(novo_ligado: bool, le: &LeConf) -> bool {
    let hoje = le(CHAVE_AGENTE_COMPLETO)
        .as_deref()
        .map(|v| matches!(v, "true" | "sim" | "1"))
        .unwrap_or(false);
    hoje != novo_ligado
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
            explicacao: String::new(),
        };
    }
    if marcadas.is_empty() {
        return Decisao {
            rotulo: "Usar este modelo".to_string(),
            sensivel: false,
            dica: "Escolha pelo menos uma tarefa em \"Usar em\".".to_string(),
            explicacao: String::new(),
        };
    }
    let Some(modelo) = modelo else {
        return Decisao {
            rotulo: "Usar este modelo".to_string(),
            sensivel: false,
            dica: "Selecione um modelo na lista.".to_string(),
            explicacao: String::new(),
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
        "Nada a mudar: esta tarefa já usa este modelo e este esforço.".to_string()
    } else {
        "Nada a mudar: as tarefas marcadas já usam este modelo.".to_string()
    };
    let explicacao = if sensivel {
        String::new()
    } else if marcadas.len() == 1 {
        "Para gravar, marque outra tarefa em \"Usar em\", escolha outro modelo ou mude o nível de esforço."
            .to_string()
    } else {
        "Para gravar, escolha outro modelo ou mude o nível de esforço. Cada tarefa marcada recebe o nível do menu."
            .to_string()
    };

    Decisao {
        rotulo,
        sensivel,
        dica,
        explicacao,
    }
}

/// Nomes curtos das tarefas, na ordem do painel, que usam `provedor:modelo`.
pub fn tarefas_no_modelo(provedor: &str, modelo: &str, le: &LeConf) -> Vec<String> {
    let alvo = referencia_nuvem(provedor, modelo);
    TAREFAS
        .iter()
        .filter(|(_, chave)| le(chave).as_deref().map(str::trim) == Some(alvo.as_str()))
        .map(|(id, _)| crate::ui::ia_ref::nome_tarefa(id))
        .collect()
}

pub fn selo_lista(nomes: &[impl AsRef<str>]) -> String {
    if nomes.is_empty() {
        return String::new();
    }
    if nomes.len() <= 2 {
        format!(
            "Em uso: {}",
            nomes
                .iter()
                .map(|n| n.as_ref())
                .collect::<Vec<_>>()
                .join(", ")
        )
    } else {
        let primeiros: Vec<&str> = nomes.iter().take(2).map(|n| n.as_ref()).collect();
        format!("Em uso: {}, +{}", primeiros.join(", "), nomes.len() - 2)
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

    fn decidir_groq_llama(marcadas: &[Tarefa], le: &LeConf) -> Decisao {
        decisao(
            marcadas,
            "groq",
            Some("llama"),
            None,
            false,
            None,
            le,
            None,
            false,
            None,
            None,
        )
    }

    #[test]
    fn quando_nada_muda_a_dica_e_curta_e_o_resto_vai_no_balao() {
        let le = mapa(&[
            ("modelo_chat", "groq:llama"),
            ("modelo_acoes", "groq:llama"),
        ]);
        let uma = decidir_groq_llama(&[TAREFAS[1]], &*le);
        assert!(!uma.sensivel);
        assert!(uma.dica.starts_with("Nada a mudar"), "{}", uma.dica);
        assert!(uma.dica.chars().count() <= 64, "{}", uma.dica);
        assert!(uma.explicacao.contains("Usar em"));
        let varias = decidir_groq_llama(&[TAREFAS[1], TAREFAS[3]], &*le);
        assert!(!varias.sensivel);
        assert!(varias.dica.chars().count() <= 64, "{}", varias.dica);
        assert!(varias
            .explicacao
            .contains("Cada tarefa marcada recebe o nível"));
    }

    #[test]
    fn com_o_botao_ligado_nao_ha_explicacao_a_mais() {
        let le = mapa(&[("modelo_chat", "openai:gpt")]);
        let d = decidir_groq_llama(&[TAREFAS[1]], &*le);
        assert!(d.sensivel);
        assert!(d.explicacao.is_empty());
    }

    #[test]
    fn o_nivel_vale_para_todas_as_tarefas_marcadas_inclusive_as_que_ja_usam_o_modelo() {
        let le = mapa(&[
            ("modelo_chat", "cli-codex:gpt-6-luna"),
            ("esforco_chat", "high"),
            ("modelo_acoes", "groq:llama"),
        ]);
        let chat = TAREFAS[1];
        let acoes = TAREFAS[3];
        let pares = pares_gravacao(
            &[chat, acoes],
            "cli-codex",
            "gpt-6-luna",
            Some("low"),
            &*le,
            true,
            true,
        );
        let ch = |k: &str| pares.iter().any(|(c, v)| c == k && v == "low");
        assert!(
            ch("esforco_chat"),
            "o chat já usava o modelo, mas estava marcado: ganha o nível do menu"
        );
        assert!(pairs_contains_modelo(
            &pares,
            "modelo_acoes",
            "cli-codex:gpt-6-luna"
        ));
        assert!(ch("esforco_acoes"));
        assert!(tarefa_mudaria(
            chat,
            "cli-codex",
            "gpt-6-luna",
            Some("low"),
            &*le,
            true
        ));
        // Sem mudar o nível (já é "high"), o chat marcado não tem o que gravar.
        assert!(!tarefa_mudaria(
            chat,
            "cli-codex",
            "gpt-6-luna",
            Some("high"),
            &*le,
            true
        ));
        assert!(tarefa_mudaria(
            acoes,
            "cli-codex",
            "gpt-6-luna",
            Some("low"),
            &*le,
            true
        ));
    }

    #[test]
    fn esforco_pode_mudar_so_com_uma_tarefa_marcada() {
        let le = mapa(&[
            ("modelo_chat", "cli-codex:gpt-6-luna"),
            ("esforco_chat", "high"),
        ]);
        let chat = TAREFAS[1];
        assert!(tarefa_mudaria(
            chat,
            "cli-codex",
            "gpt-6-luna",
            Some("low"),
            &*le,
            true
        ));
        let pares = pares_gravacao(
            &[chat],
            "cli-codex",
            "gpt-6-luna",
            Some("low"),
            &*le,
            true,
            true,
        );
        assert_eq!(pares.len(), 1);
        assert_eq!(pares[0].0, "esforco_chat");
        assert_eq!(pares[0].1, "low");
    }

    fn pairs_contains_modelo(pares: &[(String, String)], chave: &str, valor: &str) -> bool {
        pares.iter().any(|(c, v)| c == chave && v == valor)
    }

    #[test]
    fn corretor_lento_nao_entra_na_gravacao() {
        let corretor = TAREFAS[0];
        let pares = pares_gravacao(
            &[corretor],
            "cli-codex",
            "padrao",
            None,
            &*mapa(&[]),
            false,
            false,
        );
        assert!(pares.is_empty());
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
