//! Referência `provedor:modelo` vs caminho local e helpers puros do JSON de provedores.

use rust_i18n::t;
use serde_json::Value;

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

pub fn nome_programa_corretor(referencia: &str) -> String {
    parse_referencia_nuvem(referencia)
        .map(|(p, _)| nome_provedor_curto(&p.to_lowercase()))
        .unwrap_or_else(|| t!("dash.modelos.modelo_escolhido").into())
}

/// O nome do arquivo de um modelo, sem a pasta e sem o `.gguf`.
pub fn nome_do_arquivo(caminho: &str) -> String {
    let nome = std::path::Path::new(caminho)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| caminho.to_string());
    let sem_extensao = nome
        .len()
        .checked_sub(5)
        .filter(|&i| nome.is_char_boundary(i) && nome[i..].eq_ignore_ascii_case(".gguf"));
    match sem_extensao {
        Some(i) => nome[..i].to_string(),
        None => nome,
    }
}

/// "732 MB" ou "2,6 GB".
pub fn tamanho_do_modelo(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.0).replace('.', ",")
    } else {
        format!("{mb} MB")
    }
}

/// Um modelo de `--modelos` (`locais`): o nome do catálogo ("Qwen 3.5 4B") ou o do arquivo, e o tamanho.
pub fn modelo_local(m: &Value, catalogo: &[Value]) -> (String, String) {
    let arquivo = m["arquivo"].as_str().unwrap_or("");
    let nome = catalogo
        .iter()
        .find(|c| c["arquivo"].as_str() == Some(arquivo))
        .and_then(|c| c["nome"].as_str())
        .map(String::from)
        .unwrap_or_else(|| nome_do_arquivo(arquivo));
    (nome, tamanho_do_modelo(m["mb"].as_u64().unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testes_i18n::com_idioma;
    use serde_json::json;

    #[test]
    fn o_nome_do_arquivo_do_modelo_perde_a_pasta_e_o_gguf() {
        assert_eq!(
            nome_do_arquivo("/home/ana/m/Qwen3.5-4B-Q4_K_M.gguf"),
            "Qwen3.5-4B-Q4_K_M"
        );
        assert_eq!(
            nome_do_arquivo("Qwen3.5-4B-Q4_K_M.gguf"),
            "Qwen3.5-4B-Q4_K_M"
        );
        assert_eq!(nome_do_arquivo("~/m/MAIUSCULO.GGUF"), "MAIUSCULO");
        assert_eq!(nome_do_arquivo("sem-extensao"), "sem-extensao");
        assert_eq!(nome_do_arquivo(".gguf"), "");
        assert_eq!(nome_do_arquivo("ação.gguf"), "ação");
    }

    #[test]
    fn o_tamanho_dos_modelos() {
        assert_eq!(tamanho_do_modelo(732), "732 MB");
        assert_eq!(tamanho_do_modelo(1024), "1,0 GB");
        assert_eq!(tamanho_do_modelo(2662), "2,6 GB");
    }

    #[test]
    fn o_modelo_do_computador_leva_o_nome_do_catalogo() {
        let catalogo = [json!({"arquivo": "qwen-4b.gguf", "nome": "Qwen 3.5 4B"})];
        let no_catalogo = json!({"arquivo": "qwen-4b.gguf", "mb": 2662});
        let de_fora = json!({"arquivo": "outro-modelo.gguf", "mb": 732});
        assert_eq!(
            modelo_local(&no_catalogo, &catalogo),
            ("Qwen 3.5 4B".to_string(), "2,6 GB".to_string())
        );
        assert_eq!(
            modelo_local(&de_fora, &catalogo),
            ("outro-modelo".to_string(), "732 MB".to_string())
        );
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
