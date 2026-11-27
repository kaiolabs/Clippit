//! Referência `provedor:modelo` vs caminho local e helpers puros do JSON de provedores.

use serde_json::Value;

pub const OPCAO_NUVEM: &str = "__nuvem__";

pub const TAREFAS: &[(&str, &str, &str)] = &[
    ("corretor", "Corretor", "modelo_corretor"),
    ("chat", "Chat com a IA", "modelo_chat"),
    ("assistente", "Assistente de resposta", "modelo_assistente"),
    ("acoes", "Ações no texto", "modelo_acoes"),
    ("doutor", "Doutor", "modelo_doutor"),
];

/// Chaves de tarefa que podem apontar para a nuvem (não valem para gpu/cpu/visão/embed).
pub fn chave_e_tarefa_modelo(key: &str) -> Option<(&str, &str)> {
    TAREFAS
        .iter()
        .find(|(_, _, k)| *k == key)
        .map(|(id, nome, _)| (*id, *nome))
}

fn id_provedor_valido(prov: &str) -> bool {
    let mut it = prov.chars();
    let Some(c) = it.next() else {
        return false;
    };
    if !c.is_ascii_lowercase() && !c.is_ascii_digit() {
        return false;
    }
    it.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

/// `provedor:modelo` remoto; caminhos começam com `/` ou `~`.
pub fn is_referencia_nuvem(s: &str) -> bool {
    if s.is_empty() || s.starts_with('/') || s.starts_with('~') {
        return false;
    }
    let Some((prov, rest)) = s.split_once(':') else {
        return false;
    };
    id_provedor_valido(prov) && !rest.is_empty()
}

pub fn parse_referencia_nuvem(s: &str) -> Option<(&str, &str)> {
    if !is_referencia_nuvem(s) {
        return None;
    }
    let (prov, modelo) = s.split_once(':')?;
    Some((prov, modelo))
}

pub fn referencia_nuvem(provedor: &str, modelo: &str) -> String {
    format!("{provedor}:{modelo}")
}

/// Rótulo na lista de modelos do painel Modelos de IA.
pub fn rotulo_referencia_nuvem(s: &str) -> String {
    match parse_referencia_nuvem(s) {
        Some((p, m)) => format!("Nuvem · {p}: {m}"),
        None => s.to_string(),
    }
}

/// O mesmo rótulo, com o esforço que a tarefa usa ("Nuvem · cli-claude: opus · esforço Alto"). Esforço
/// vazio, ou um modelo que não é da nuvem, fica como `rotulo_referencia_nuvem`.
pub fn rotulo_referencia_nuvem_com_esforco(s: &str, esforco: Option<&str>) -> String {
    let rotulo = rotulo_referencia_nuvem(s);
    match esforco.map(str::trim).filter(|e| !e.is_empty()) {
        Some(nivel) if parse_referencia_nuvem(s).is_some() => {
            format!("{rotulo} · esforço {}", super::esforco::rotulo(nivel))
        }
        _ => rotulo,
    }
}

pub fn format_uso_hoje(u: &Value) -> String {
    let pedidos = u["pedidos"].as_u64().unwrap_or(0);
    let pedidos = if pedidos == 1 {
        "1 pedido".to_string()
    } else {
        format!("{pedidos} pedidos")
    };
    let tok = u["tokens_entrada"].as_u64().unwrap_or(0) + u["tokens_saida"].as_u64().unwrap_or(0);
    let mil = tok as f64 / 1000.0;
    if mil >= 1.0 {
        let mil_txt = format!("{mil:.1}").replace('.', ",");
        format!("Hoje: {pedidos}, {mil_txt} mil tokens")
    } else {
        format!("Hoje: {pedidos}, {tok} tokens")
    }
}

/// Monta o vetor completo para `clippit-correct --provedor-modelos`.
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
    serde_json::from_str(out.trim()).unwrap_or(Value::Null)
}

/// Nome curto do provedor para itens "Igual ao Chat: …" (sem carregar o catálogo inteiro).
pub fn nome_provedor_curto(id: &str) -> String {
    match id {
        "cli-codex" => "Codex".into(),
        "cli-claude" => "Claude Code".into(),
        "openrouter" => "OpenRouter".into(),
        "openai" => "OpenAI".into(),
        "groq" => "Groq".into(),
        "ollama" => "Ollama".into(),
        "casa" => "Em casa".into(),
        other => other.to_string(),
    }
}

/// "Codex · gpt-6-luna" ou com esforço.
pub fn rotulo_curto_nuvem(s: &str, esforco: Option<&str>) -> String {
    let Some((prov, modelo)) = parse_referencia_nuvem(s) else {
        return s.to_string();
    };
    let base = format!("{} · {}", nome_provedor_curto(prov), modelo);
    match esforco.map(str::trim).filter(|e| !e.is_empty()) {
        Some(nivel) => format!("{base} · esforço {}", super::esforco::rotulo(nivel)),
        None => base,
    }
}

/// Referências de nuvem que outras tarefas já usam, para copiar no combo da página Modelos.
/// `(id da tarefa de origem, rótulo no combo, referência provedor:modelo)`.
pub fn iguais_outras_tarefas(chave_atual: &str) -> Vec<(&'static str, String, String)> {
    TAREFAS
        .iter()
        .filter(|(_, _, chave)| *chave != chave_atual)
        .filter_map(|(id, nome, chave)| {
            let valor = super::conf::get(chave)?;
            if !is_referencia_nuvem(&valor) {
                return None;
            }
            let esforco = super::conf::get(&super::esforco::chave(id));
            let rotulo = format!(
                "Igual ao {nome}: {}",
                rotulo_curto_nuvem(&valor, esforco.as_deref())
            );
            Some((*id, rotulo, valor))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reconhece_provedor_modelo() {
        assert!(is_referencia_nuvem(
            "openrouter:meta-llama/llama-3.3-70b-instruct:free"
        ));
        assert!(!is_referencia_nuvem("/home/u/m.gguf"));
        assert!(!is_referencia_nuvem("~/m.gguf"));
        assert!(!is_referencia_nuvem(""));
    }

    #[test]
    fn parse_só_primeiro_dois_pontos() {
        let (p, m) = parse_referencia_nuvem("openrouter:meta:free").unwrap();
        assert_eq!(p, "openrouter");
        assert_eq!(m, "meta:free");
    }

    #[test]
    fn rotulo_nuvem() {
        assert_eq!(
            rotulo_referencia_nuvem("openrouter:llama"),
            "Nuvem · openrouter: llama"
        );
    }

    #[test]
    fn rotulo_nuvem_com_esforco() {
        let ref_claude = "cli-claude:claude-opus-4-7";
        assert_eq!(
            rotulo_referencia_nuvem_com_esforco(ref_claude, Some("high")),
            "Nuvem · cli-claude: claude-opus-4-7 · esforço Alto"
        );
        assert_eq!(
            rotulo_referencia_nuvem_com_esforco(ref_claude, Some("xhigh")),
            "Nuvem · cli-claude: claude-opus-4-7 · esforço Extra alto"
        );
        // Sem esforço guardado (ou só espaços): o rótulo de sempre.
        for vazio in [None, Some(""), Some("  ")] {
            assert_eq!(
                rotulo_referencia_nuvem_com_esforco(ref_claude, vazio),
                "Nuvem · cli-claude: claude-opus-4-7"
            );
        }
        // Modelo local não tem esforço, mesmo que sobre um valor guardado.
        assert_eq!(
            rotulo_referencia_nuvem_com_esforco("/home/ana/m.gguf", Some("high")),
            "/home/ana/m.gguf"
        );
    }

    #[test]
    fn formato_uso_hoje() {
        let pouco = json!({"pedidos": 3, "tokens_entrada": 400, "tokens_saida": 99});
        assert_eq!(format_uso_hoje(&pouco), "Hoje: 3 pedidos, 499 tokens");
        let muito = json!({"pedidos": 1, "tokens_entrada": 1200, "tokens_saida": 300});
        assert_eq!(format_uso_hoje(&muito), "Hoje: 1 pedido, 1,5 mil tokens");
        assert_eq!(format_uso_hoje(&Value::Null), "Hoje: 0 pedidos, 0 tokens");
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
        let dados = parse_json_resposta(PROVEDORES);
        assert_eq!(
            format_uso_hoje(&dados["uso_hoje"]),
            "Hoje: 1 pedido, 1,5 mil tokens"
        );
    }
}
