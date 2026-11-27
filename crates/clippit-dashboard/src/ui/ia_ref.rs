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

pub fn provedor_pronto(p: &Value) -> bool {
    if p.get("cli").is_some_and(|c| !c.is_null()) {
        let cli = &p["cli"];
        return cli["instalado"].as_bool() == Some(true) && cli["logado"].as_bool() == Some(true);
    }
    if p["precisa_chave"].as_bool() == Some(true) {
        return p["tem_chave"].as_bool() == Some(true);
    }
    true
}

pub fn subtitulo_estado_provedor(p: &Value) -> String {
    if p.get("cli").is_some_and(|c| !c.is_null()) {
        let cli = &p["cli"];
        if cli["instalado"].as_bool() != Some(true) {
            return "Instale o programa".into();
        }
        if cli["logado"].as_bool() != Some(true) {
            let dica = cli["dica_login"].as_str().unwrap_or("faça login");
            return format!("Entre com: {dica}");
        }
        return "Pronto".into();
    }
    if p["precisa_chave"].as_bool() == Some(true) && p["tem_chave"].as_bool() != Some(true) {
        return "Sem chave".into();
    }
    "Pronto".into()
}

pub fn selo_localidade(p: &Value) -> &'static str {
    if p["nuvem"].as_bool() == Some(false) {
        "Neste computador"
    } else {
        "Nuvem"
    }
}

pub fn format_contexto(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.0} M de contexto", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1024 {
        format!("{} mil de contexto", tokens / 1024)
    } else {
        format!("{tokens} de contexto")
    }
}

pub fn format_uso_hoje(u: &Value) -> String {
    let pedidos = u["pedidos"].as_u64().unwrap_or(0);
    let tok = u["tokens_entrada"].as_u64().unwrap_or(0) + u["tokens_saida"].as_u64().unwrap_or(0);
    let mil = tok as f64 / 1000.0;
    if mil >= 1.0 {
        let mil_txt = format!("{mil:.1}").replace('.', ",");
        format!("Hoje: {pedidos} pedidos, {mil_txt} mil tokens")
    } else {
        format!("Hoje: {pedidos} pedidos, {tok} tokens")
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

pub fn subtitulo_modelo_lista(m: &Value) -> String {
    let id = m["id"].as_str().unwrap_or("");
    let ctx = m["contexto"].as_u64().unwrap_or(0);
    let mut parts = vec![id.to_string(), format_contexto(ctx)];
    if m["gratis"].as_bool() == Some(true) {
        parts.push("grátis".into());
    }
    parts.join(" · ")
}

pub fn parse_json_resposta(out: &str) -> Value {
    serde_json::from_str(out.trim()).unwrap_or(Value::Null)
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
    fn provedor_pronto_chave_e_cli() {
        assert!(provedor_pronto(&json!({"precisa_chave": false})));
        assert!(!provedor_pronto(
            &json!({"precisa_chave": true, "tem_chave": false})
        ));
        assert!(provedor_pronto(
            &json!({"precisa_chave": true, "tem_chave": true})
        ));
        assert!(!provedor_pronto(&json!({
            "cli": {"instalado": false, "logado": false}
        })));
        assert!(provedor_pronto(&json!({
            "cli": {"instalado": true, "logado": true}
        })));
    }

    #[test]
    fn subtitulo_estado() {
        assert_eq!(
            subtitulo_estado_provedor(&json!({"precisa_chave": true, "tem_chave": false})),
            "Sem chave"
        );
    }

    #[test]
    fn formato_contexto_e_uso() {
        assert!(format_contexto(131072).contains("128 mil"));
        let uso = json!({"pedidos": 3, "tokens_entrada": 1000, "tokens_saida": 500});
        assert!(format_uso_hoje(&uso).contains("3 pedidos"));
    }

    #[test]
    fn argv_filtros_modelos() {
        let v = argv_provedor_modelos("x", true, true, false, Some("q"), true);
        assert!(v.contains(&"--gratis".to_string()));
        assert!(v.contains(&"--busca".to_string()));
        assert!(v.contains(&"q".to_string()));
    }

    #[test]
    fn parse_fixture_provedores() {
        let v = json!({"nuvem": false, "limite_dia": 500, "provedores": [{"id": "openrouter"}], "uso_hoje": {"pedidos": 0}});
        assert_eq!(v["nuvem"], false);
        assert_eq!(v["provedores"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn parse_fixture_provedor_modelos() {
        let v = json!({
            "provedor": "openrouter",
            "modelos": [{"id": "meta-llama/llama-3.3-70b-instruct:free", "contexto": 131072, "gratis": true}],
            "total": 1
        });
        assert_eq!(v["provedor"], "openrouter");
        assert_eq!(v["modelos"].as_array().unwrap().len(), 1);
    }
}
