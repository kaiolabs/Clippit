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

/// `provedor:modelo` remoto; caminhos começam com `/` ou `~`.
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

/// "padrao" é o modelo que o próprio programa escolhe; a pessoa lê "modelo padrão", como no lançador.
fn nome_do_modelo(modelo: &str) -> &str {
    if modelo == "padrao" {
        "modelo padrão"
    } else {
        modelo
    }
}

/// Como a página Modelos de IA e o seletor falam de uma escolha de nuvem: "Codex · gpt-6-luna" ou, com o
/// esforço que a tarefa usa, "Codex · gpt-6-luna · esforço Baixo". É o mesmo texto que o lançador mostra
/// (`clippit-correct --ia-rotulos`). Quem não é referência de nuvem (um caminho de arquivo) fica como veio.
pub fn rotulo_curto_nuvem(s: &str, esforco: Option<&str>) -> String {
    let Some((prov, modelo)) = parse_referencia_nuvem(s) else {
        return s.to_string();
    };
    let base = format!(
        "{} · {}",
        nome_provedor_curto(&prov.to_lowercase()),
        nome_do_modelo(modelo)
    );
    match esforco.map(str::trim).filter(|e| !e.is_empty()) {
        Some(nivel) => format!("{base} · esforço {}", super::esforco::rotulo(nivel)),
        None => base,
    }
}

/// `rapido == false` no JSON de `--provedores` (Codex, Claude Code).
pub fn provedor_rapido(id: &str, mapa: &std::collections::HashMap<String, bool>) -> bool {
    mapa.get(id).copied().unwrap_or(true)
}

/// Referência de nuvem que o Corretor não pode usar (provedor lento).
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

/// Referências de nuvem que outras tarefas já usam, para copiar no combo da página Modelos.
/// `(id da tarefa de origem, rótulo no combo, referência provedor:modelo)`.
pub fn iguais_outras_tarefas(
    chave_atual: &str,
    rapido_por_id: Option<&std::collections::HashMap<String, bool>>,
) -> Vec<(&'static str, String, String)> {
    let filtra_corretor = chave_atual == "modelo_corretor";
    TAREFAS
        .iter()
        .filter(|(_, _, chave)| *chave != chave_atual)
        .filter_map(|(id, nome, chave)| {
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
            let rotulo = format!(
                "Igual ao {nome}: {}",
                rotulo_curto_nuvem(&valor, esforco.as_deref())
            );
            Some((*id, rotulo, valor))
        })
        .collect()
}

/// Nome do programa para avisos (`cli-codex` → Codex).
pub fn nome_programa_corretor(referencia: &str) -> String {
    parse_referencia_nuvem(referencia)
        .map(|(p, _)| nome_provedor_curto(&p.to_lowercase()))
        .unwrap_or_else(|| "modelo escolhido".to_string())
}

/// O aviso de que o Corretor aponta para um programa lento. O que acontece enquanto isso depende de a pessoa deixar
/// o modelo local assumir (`nuvem_fallback_local`, ligado de fábrica): sem ele, só o dicionário corrige.
pub fn texto_aviso_corretor(programa: &str, reserva_local: bool) -> String {
    let quem_corrige = if reserva_local {
        "o modelo do seu computador"
    } else {
        "o dicionário"
    };
    format!(
        "O Corretor precisa responder em menos de 1 segundo e o {programa} leva vários. \
         Enquanto isso o Corretor usa {quem_corrige}. Escolha outro modelo."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn aviso_do_corretor_diz_quem_corrige_de_verdade() {
        let com = texto_aviso_corretor("Codex", true);
        let sem = texto_aviso_corretor("Codex", false);
        assert!(com.contains("o Codex leva vários"));
        assert!(com.contains("usa o modelo do seu computador"));
        assert!(sem.contains("usa o dicionário"));
        assert!(!sem.contains("modelo do seu computador"));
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
        assert_eq!(
            rotulo_curto_nuvem("openrouter:llama", None),
            "OpenRouter · llama"
        );
        // Um provedor que o painel não conhece fica com o id que o usuário deu.
        assert_eq!(
            rotulo_curto_nuvem("meu-servidor:qwen", None),
            "meu-servidor · qwen"
        );
    }

    #[test]
    fn rotulo_com_esforco() {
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
    }

    #[test]
    fn o_modelo_padrao_do_programa_tem_nome_de_gente() {
        assert_eq!(
            rotulo_curto_nuvem("cli-codex:padrao", Some("high")),
            "Codex · modelo padrão · esforço Alto"
        );
        assert_eq!(
            rotulo_curto_nuvem("cli-claude:padrao", None),
            "Claude Code · modelo padrão"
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
