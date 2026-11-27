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

/// `nuvem: false` vale para este computador e para a rede local, então o selo diz só "Local".
pub fn selo_localidade(p: &Value) -> &'static str {
    if p["nuvem"].as_bool() == Some(false) {
        "Local"
    } else {
        "Nuvem"
    }
}

/// Tamanho da janela de contexto como os provedores a anunciam (131072 → "131 mil").
pub fn format_contexto(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let milhoes = format!("{:.1}", tokens as f64 / 1_000_000.0);
        let milhoes = milhoes.trim_end_matches(".0").replace('.', ",");
        format!("{milhoes} M de contexto")
    } else if tokens >= 1000 {
        format!("{} mil de contexto", (tokens + 500) / 1000)
    } else {
        format!("{tokens} de contexto")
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

/// Linha de um modelo na lista. `contexto` vem `null` quando o provedor não informa (a maioria só lista os ids).
pub fn subtitulo_modelo_lista(m: &Value) -> String {
    let id = m["id"].as_str().unwrap_or("");
    let mut parts = vec![id.to_string()];
    if let Some(ctx) = m["contexto"].as_u64().filter(|c| *c > 0) {
        parts.push(format_contexto(ctx));
    }
    if m["gratis"].as_bool() == Some(true) {
        parts.push("grátis".into());
    }
    parts.join(" · ")
}

/// Linhas que a lista de modelos mostra de uma vez: o OpenRouter passa de quatrocentos modelos e criar
/// todas as linhas trava a janela por alguns segundos.
pub const MAXIMO_NA_LISTA: usize = 200;

/// O texto sob a lista de modelos, a partir da resposta de `--provedor-modelos`.
pub fn status_lista_modelos(v: &Value) -> String {
    let total = v["modelos"].as_array().map_or(0, Vec::len);
    // `do_cache` com `erro` é a lista de uma consulta antiga, usada porque a nova falhou; `do_cache`
    // sozinho é uma lista de menos de uma hora e não precisa de aviso.
    let mut texto = match v["erro"].as_str() {
        Some(e) if v["do_cache"].as_bool() == Some(true) => {
            format!("{e} Mostrando a última lista guardada.")
        }
        Some(e) => e.to_string(),
        None if total == 0 => "Nenhum modelo encontrado".to_string(),
        None => String::new(),
    };
    if total > MAXIMO_NA_LISTA {
        if !texto.is_empty() {
            texto.push(' ');
        }
        texto.push_str(&format!(
            "Mostrando {MAXIMO_NA_LISTA} de {total}; use a busca ou os filtros para achar o resto."
        ));
    }
    texto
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
    fn subtitulo_estado() {
        assert_eq!(
            subtitulo_estado_provedor(&json!({"precisa_chave": true, "tem_chave": false})),
            "Sem chave"
        );
        assert_eq!(
            subtitulo_estado_provedor(&json!({"precisa_chave": true, "tem_chave": true})),
            "Pronto"
        );
        assert_eq!(
            subtitulo_estado_provedor(&json!({"cli": {"instalado": false, "logado": false}})),
            "Instale o programa"
        );
        assert_eq!(
            subtitulo_estado_provedor(&json!({
                "cli": {"instalado": true, "logado": false, "dica_login": "claude auth login"}
            })),
            "Entre com: claude auth login"
        );
    }

    #[test]
    fn formato_contexto() {
        assert_eq!(format_contexto(512), "512 de contexto");
        assert_eq!(format_contexto(8192), "8 mil de contexto");
        assert_eq!(format_contexto(128_000), "128 mil de contexto");
        assert_eq!(format_contexto(131_072), "131 mil de contexto");
        assert_eq!(format_contexto(1_000_000), "1 M de contexto");
        assert_eq!(format_contexto(1_048_576), "1 M de contexto");
        assert_eq!(format_contexto(1_500_000), "1,5 M de contexto");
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

    #[test]
    fn texto_sob_a_lista_de_modelos() {
        let lista = |n: usize| {
            (0..n)
                .map(|i| json!({"id": format!("m{i}")}))
                .collect::<Vec<_>>()
        };
        // Lista normal, ou do cache ainda válido: sem aviso.
        assert_eq!(status_lista_modelos(&json!({"modelos": lista(3)})), "");
        assert_eq!(
            status_lista_modelos(&json!({"modelos": lista(3), "do_cache": true, "erro": null})),
            ""
        );
        assert_eq!(
            status_lista_modelos(&json!({"modelos": [], "erro": null})),
            "Nenhum modelo encontrado"
        );
        // O provedor falhou: a mensagem dele; se veio do cache, diz que a lista é a guardada.
        assert_eq!(
            status_lista_modelos(&json!({"modelos": [], "erro": "Sem conexão com X."})),
            "Sem conexão com X."
        );
        assert_eq!(
            status_lista_modelos(
                &json!({"modelos": lista(2), "do_cache": true, "erro": "Sem conexão com X."})
            ),
            "Sem conexão com X. Mostrando a última lista guardada."
        );
        // Lista maior que a janela aguenta: avisa que cortou.
        assert_eq!(
            status_lista_modelos(&json!({"modelos": lista(MAXIMO_NA_LISTA)})),
            ""
        );
        assert_eq!(
            status_lista_modelos(&json!({"modelos": lista(MAXIMO_NA_LISTA + 82)})),
            "Mostrando 200 de 282; use a busca ou os filtros para achar o resto."
        );
    }

    // Respostas reais do backend (`clippit-correct --provedores` e `--provedor-modelos`). O teste
    // `scripts/tests/test_comandos.py` confere que o backend continua produzindo esta forma.
    const PROVEDORES: &str = include_str!("../../tests/fixtures/provedores.json");
    const MODELOS: &str = include_str!("../../tests/fixtures/provedor_modelos.json");

    fn provedor_do_backend(dados: &Value, id: &str) -> Value {
        dados["provedores"]
            .as_array()
            .and_then(|todos| todos.iter().find(|p| p["id"] == id))
            .unwrap_or_else(|| panic!("o exemplo do backend não tem o provedor {id}"))
            .clone()
    }

    #[test]
    fn estado_dos_provedores_como_o_backend_manda() {
        let dados = parse_json_resposta(PROVEDORES);
        let estado = |id: &str| subtitulo_estado_provedor(&provedor_do_backend(&dados, id));
        assert_eq!(estado("openrouter"), "Sem chave");
        assert_eq!(estado("groq"), "Pronto");
        assert_eq!(estado("ollama"), "Pronto");
        assert_eq!(estado("cli-claude"), "Pronto");
        let selo = |id: &str| selo_localidade(&provedor_do_backend(&dados, id));
        assert_eq!(selo("openrouter"), "Nuvem");
        assert_eq!(selo("cli-claude"), "Nuvem");
        assert_eq!(selo("ollama"), "Local");
        assert_eq!(selo("casa"), "Local");
    }

    #[test]
    fn uso_de_hoje_como_o_backend_manda() {
        let dados = parse_json_resposta(PROVEDORES);
        assert_eq!(
            format_uso_hoje(&dados["uso_hoje"]),
            "Hoje: 1 pedido, 1,5 mil tokens"
        );
    }

    #[test]
    fn lista_de_modelos_como_o_backend_manda() {
        let dados = parse_json_resposta(MODELOS);
        let linhas: Vec<String> = dados["modelos"]
            .as_array()
            .expect("o exemplo do backend traz a lista de modelos")
            .iter()
            .map(subtitulo_modelo_lista)
            .collect();
        assert_eq!(
            linhas,
            [
                "openai/gpt-4o-mini · 128 mil de contexto",
                "meta-llama/llama-3.3-70b-instruct:free · 131 mil de contexto · grátis",
                // Só o id: o provedor não informa o contexto (vem null).
                "gpt-4o-mini-2024-07-18",
            ]
        );
    }
}
