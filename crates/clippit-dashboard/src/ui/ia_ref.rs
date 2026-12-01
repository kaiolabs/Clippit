//! Referência `provedor:modelo` vs caminho local e helpers puros do JSON de provedores.

use rust_i18n::t;
use serde_json::Value;

pub const OPCAO_NUVEM: &str = "__nuvem__";

/// `(id da tarefa, chave modelo_* no corretor.conf)`.
pub const TAREFAS: &[(&str, &str)] = &[
    ("corretor", "modelo_corretor"),
    ("chat", "modelo_chat"),
    ("assistente", "modelo_assistente"),
    ("acoes", "modelo_acoes"),
    ("doutor", "modelo_doutor"),
];

pub fn nome_tarefa(id: &str) -> String {
    match id {
        "corretor" => t!("dash.modelos.tarefa_corretor").into(),
        "chat" => t!("dash.modelos.tarefa_chat").into(),
        "assistente" => t!("dash.modelos.tarefa_assistente").into(),
        "acoes" => t!("dash.modelos.tarefa_acoes").into(),
        "doutor" => t!("dash.modelos.tarefa_doutor").into(),
        outro => outro.to_string(),
    }
}

pub fn descricao_tarefa(id: &str) -> String {
    match id {
        "corretor" => t!("dash.modelos.tarefa_corretor_desc").into(),
        "chat" => t!("dash.modelos.tarefa_chat_desc").into(),
        "assistente" => t!("dash.modelos.tarefa_assistente_desc").into(),
        "acoes" => t!("dash.modelos.tarefa_acoes_desc").into(),
        "doutor" => t!("dash.modelos.tarefa_doutor_desc").into(),
        _ => String::new(),
    }
}

/// Chaves de tarefa que podem apontar para a nuvem.
pub fn chave_e_tarefa_modelo(key: &str) -> Option<(&str, String)> {
    TAREFAS
        .iter()
        .find(|(_, k)| *k == key)
        .map(|(id, _)| (*id, nome_tarefa(id)))
}

fn id_provedor_valido(prov: &str) -> bool {
    let prov = prov.trim();
    let mut it = prov.chars();
    let Some(c) = it.next() else {
        return false;
    };
    if !c.is_ascii_lowercase() && !c.is_ascii_digit() {
        return false;
    }
    it.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

pub fn is_referencia_nuvem(s: &str) -> bool {
    if s.is_empty() || s.starts_with('/') || s.starts_with('~') {
        return false;
    }
    let Some((prov, rest)) = s.split_once(':') else {
        return false;
    };
    if rest.is_empty() || rest.to_lowercase().ends_with(".gguf") {
        return false;
    }
    id_provedor_valido(&prov.to_lowercase())
}

pub fn parse_referencia_nuvem(s: &str) -> Option<(&str, &str)> {
    if !is_referencia_nuvem(s) {
        return None;
    }
    let (prov, modelo) = s.split_once(':')?;
    Some((prov.trim(), modelo))
}

pub fn referencia_nuvem(provedor: &str, modelo: &str) -> String {
    format!("{provedor}:{modelo}")
}

pub fn format_uso_hoje(u: &Value) -> String {
    let pedidos = u["pedidos"].as_u64().unwrap_or(0);
    let pedidos_txt: String = if pedidos == 1 {
        t!("dash.modelos.pedido_um").into()
    } else {
        t!("dash.modelos.pedidos_varios", n = pedidos).into()
    };
    let tok = u["tokens_entrada"].as_u64().unwrap_or(0) + u["tokens_saida"].as_u64().unwrap_or(0);
    let mil = tok as f64 / 1000.0;
    let tokens_txt: String = if mil >= 1.0 {
        let mil_txt = format!("{mil:.1}").replace('.', ",");
        t!("dash.modelos.tokens_mil", mil = mil_txt).into()
    } else {
        t!("dash.modelos.tokens_contagem", n = tok).into()
    };
    t!(
        "dash.modelos.uso_hoje",
        pedidos = pedidos_txt,
        tokens = tokens_txt
    )
    .into()
}

pub fn argv_provedor_modelos(
    id: &str,
    gratis: bool,
    tools: bool,
    visao: bool,
    busca: Option<&str>,
    atualizar: bool,
) -> Vec<String> {
    let mut v = vec!["--provedor-modelos".to_string(), id.to_string()];
    if gratis {
        v.push("--gratis".into());
    }
    if tools {
        v.push("--tools".into());
    }
    if visao {
        v.push("--visao".into());
    }
    if let Some(b) = busca {
        let t = b.trim();
        if !t.is_empty() {
            v.push("--busca".into());
            v.push(t.into());
        }
    }
    if atualizar {
        v.push("--atualizar".into());
    }
    v
}

pub fn parse_json_resposta(out: &str) -> Value {
    let trim = out.trim();
    if let Ok(v) = serde_json::from_str(trim) {
        return v;
    }
    if let Some(linha) = trim.lines().rev().find_map(|l| {
        let t = l.trim();
        (t.starts_with('{') || t.starts_with('[')).then_some(t)
    }) {
        if let Ok(v) = serde_json::from_str(linha) {
            return v;
        }
    }
    Value::Null
}

pub fn nome_provedor_curto(id: &str) -> String {
    match id {
        "cli-codex" => "Codex".into(),
        "cli-claude" => "Claude Code".into(),
        "openrouter" => "OpenRouter".into(),
        "openai" => "OpenAI".into(),
        "groq" => "Groq".into(),
        "ollama" => "Ollama".into(),
        "casa" => t!("dash.modelos.provedor_curto_casa").into(),
        other => other.to_string(),
    }
}

fn nome_do_modelo(modelo: &str) -> String {
    if modelo == "padrao" {
        t!("dash.modelos.modelo_padrao_rotulo").into()
    } else {
        modelo.to_string()
    }
}

pub fn rotulo_curto_nuvem(s: &str, esforco: Option<&str>) -> String {
    let Some((prov, modelo)) = parse_referencia_nuvem(s) else {
        return s.to_string();
    };
    let base = t!(
        "dash.modelos.rotulo_nuvem_base",
        provedor = nome_provedor_curto(&prov.to_lowercase()),
        modelo = nome_do_modelo(modelo)
    )
    .into();
    match esforco.map(str::trim).filter(|e| !e.is_empty()) {
        Some(nivel) => t!(
            "dash.modelos.rotulo_nuvem_esforco",
            base = base,
            nivel = super::esforco::rotulo(nivel)
        )
        .into(),
        None => base,
    }
}

pub fn provedor_rapido(id: &str, mapa: &std::collections::HashMap<String, bool>) -> bool {
    mapa.get(id).copied().unwrap_or(true)
}

pub fn corretor_rejeita_referencia(
    referencia: &str,
    rapido_por_id: &std::collections::HashMap<String, bool>,
) -> bool {
    let Some((prov, _)) = parse_referencia_nuvem(referencia) else {
        return false;
    };
    !provedor_rapido(&prov.to_lowercase(), rapido_por_id)
}

pub fn mapa_rapido_de_provedores(dados: &Value) -> std::collections::HashMap<String, bool> {
    let mut out = std::collections::HashMap::new();
    for p in dados["provedores"].as_array().into_iter().flatten() {
        if let Some(id) = p["id"].as_str() {
            out.insert(
                id.to_string(),
                p["capacidades"]["rapido"].as_bool() != Some(false),
            );
        }
    }
    out
}

pub fn iguais_outras_tarefas(
    chave_atual: &str,
    rapido_por_id: Option<&std::collections::HashMap<String, bool>>,
) -> Vec<(&'static str, String, String)> {
    let filtra_corretor = chave_atual == "modelo_corretor";
    TAREFAS
        .iter()
        .filter(|(_, chave)| *chave != chave_atual)
        .filter_map(|(id, chave)| {
            let valor = super::conf::get(chave)?;
            if !is_referencia_nuvem(&valor) {
                return None;
            }
            if filtra_corretor {
                if let Some(mapa) = rapido_por_id {
                    if corretor_rejeita_referencia(&valor, mapa) {
                        return None;
                    }
                }
            }
            let esforco = super::conf::get(&super::esforco::chave(id));
            let nome = nome_tarefa(id);
            let rotulo = t!(
                "dash.modelos.igual_outra_tarefa",
                nome = nome,
                rotulo = rotulo_curto_nuvem(&valor, esforco.as_deref())
            );
            Some((*id, rotulo.into(), valor))
        })
        .collect()
}

pub fn nome_programa_corretor(referencia: &str) -> String {
    parse_referencia_nuvem(referencia)
        .map(|(p, _)| nome_provedor_curto(&p.to_lowercase()))
        .unwrap_or_else(|| t!("dash.modelos.modelo_escolhido").into())
}

pub fn texto_aviso_corretor(programa: &str, reserva_local: bool) -> String {
    let quem = if reserva_local {
        t!("dash.modelos.quem_corrige_local")
    } else {
        t!("dash.modelos.quem_corrige_dicionario")
    };
    t!(
        "dash.modelos.aviso_corretor_corpo",
        programa = programa,
        quem = quem
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testes_i18n::com_idioma;
    use serde_json::json;

    #[test]
    fn aviso_do_corretor_diz_quem_corrige_de_verdade() {
        com_idioma("pt", || {
            let com = texto_aviso_corretor("Codex", true);
            let sem = texto_aviso_corretor("Codex", false);
            assert!(com.contains("o Codex leva vários"));
            assert!(com.contains("usa o modelo do seu computador"));
            assert!(sem.contains("usa o dicionário"));
            assert!(!sem.contains("modelo do seu computador"));
        });
    }

    #[test]
    fn reconhece_provedor_modelo() {
        assert!(is_referencia_nuvem(
            "openrouter:meta-llama/llama-3.3-70b-instruct:free"
        ));
        assert!(is_referencia_nuvem("Groq:llama3"));
        assert!(is_referencia_nuvem("OPENAI:gpt-4o"));
        assert!(!is_referencia_nuvem("/home/u/m.gguf"));
        assert!(!is_referencia_nuvem("~/m.gguf"));
        assert!(!is_referencia_nuvem(""));
        assert!(!is_referencia_nuvem("Qwen3:4B.gguf"));
    }

    #[test]
    fn parse_json_tolerante_a_lixo_antes() {
        let json = r#"INFO carregando
lixo na linha
{"ok":true}
"#;
        assert_eq!(parse_json_resposta(json)["ok"], true);
        assert!(parse_json_resposta("só lixo\n").is_null());
    }

    #[test]
    fn parse_só_primeiro_dois_pontos() {
        let (p, m) = parse_referencia_nuvem("openrouter:meta:free").unwrap();
        assert_eq!(p, "openrouter");
        assert_eq!(m, "meta:free");
    }

    #[test]
    fn rotulo_com_o_nome_do_provedor() {
        com_idioma("pt", || {
            assert_eq!(
                rotulo_curto_nuvem("openrouter:llama", None),
                "OpenRouter · llama"
            );
            // Um provedor que o painel não conhece fica com o id que o usuário deu.
            assert_eq!(
                rotulo_curto_nuvem("meu-servidor:qwen", None),
                "meu-servidor · qwen"
            );
        });
    }

    #[test]
    fn rotulo_com_esforco() {
        com_idioma("pt", || {
            let ref_claude = "cli-claude:claude-opus-4-7";
            assert_eq!(
                rotulo_curto_nuvem(ref_claude, Some("high")),
                "Claude Code · claude-opus-4-7 · esforço Alto"
            );
            assert_eq!(
                rotulo_curto_nuvem(ref_claude, Some("xhigh")),
                "Claude Code · claude-opus-4-7 · esforço Extra alto"
            );
            // Sem esforço guardado (ou só espaços): só o modelo.
            for vazio in [None, Some(""), Some("  ")] {
                assert_eq!(
                    rotulo_curto_nuvem(ref_claude, vazio),
                    "Claude Code · claude-opus-4-7"
                );
            }
            // Modelo local não tem esforço, mesmo que sobre um valor guardado.
            assert_eq!(
                rotulo_curto_nuvem("/home/ana/m.gguf", Some("high")),
                "/home/ana/m.gguf"
            );
        });
    }

    #[test]
    fn o_modelo_padrao_do_programa_tem_nome_de_gente() {
        com_idioma("pt", || {
            assert_eq!(
                rotulo_curto_nuvem("cli-codex:padrao", Some("high")),
                "Codex · modelo padrão · esforço Alto"
            );
            assert_eq!(
                rotulo_curto_nuvem("cli-claude:padrao", None),
                "Claude Code · modelo padrão"
            );
        });
    }

    #[test]
    fn formato_uso_hoje() {
        com_idioma("pt", || {
            let pouco = json!({"pedidos": 3, "tokens_entrada": 400, "tokens_saida": 99});
            assert_eq!(format_uso_hoje(&pouco), "Hoje: 3 pedidos, 499 tokens");
            let muito = json!({"pedidos": 1, "tokens_entrada": 1200, "tokens_saida": 300});
            assert_eq!(format_uso_hoje(&muito), "Hoje: 1 pedido, 1,5 mil tokens");
            assert_eq!(format_uso_hoje(&Value::Null), "Hoje: 0 pedidos, 0 tokens");
        });
    }

    #[test]
    fn argv_filtros_modelos() {
        let v = argv_provedor_modelos("x", true, true, false, Some("q"), true);
        assert!(v.contains(&"--gratis".to_string()));
        assert!(v.contains(&"--busca".to_string()));
        assert!(v.contains(&"q".to_string()));
    }

    // Resposta real do backend (`clippit-correct --provedores`). O teste `scripts/tests/test_comandos.py`
    // confere que o backend continua produzindo esta forma; a lista de modelos é testada em
    // `provedores/seletor/modelo.rs`.
    const PROVEDORES: &str = include_str!("../../tests/fixtures/provedores.json");

    #[test]
    fn uso_de_hoje_como_o_backend_manda() {
        com_idioma("pt", || {
            let dados = parse_json_resposta(PROVEDORES);
            assert_eq!(
                format_uso_hoje(&dados["uso_hoje"]),
                "Hoje: 1 pedido, 1,5 mil tokens"
            );
        });
    }
}
