//! Garante que todo texto que o código pede existe em português e em inglês, e que nenhum texto ficou sem uso.
//! (A paridade entre os dois idiomas no repositório todo é conferida pelo teste do dashboard; aqui é o que
//! esta ferramenta usa.)

use serde_yaml::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn achatar(prefixo: &str, valor: &Value, saida: &mut BTreeSet<String>) {
    match valor {
        Value::Mapping(mapa) => {
            for (chave, filho) in mapa {
                let Some(chave) = chave.as_str() else {
                    continue;
                };
                let completa = if prefixo.is_empty() {
                    chave.to_string()
                } else {
                    format!("{prefixo}.{chave}")
                };
                achatar(&completa, filho, saida);
            }
        }
        _ => {
            saida.insert(prefixo.to_string());
        }
    }
}

/// As chaves do dicionário da captura (`captura.*`) num idioma.
fn chaves_do_dicionario(idioma: &str) -> BTreeSet<String> {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../clippit-core/locales/captura")
        .join(format!("captura.{idioma}.yml"));
    let texto = std::fs::read_to_string(&caminho)
        .unwrap_or_else(|e| panic!("ler {}: {e}", caminho.display()));
    let valor: Value = serde_yaml::from_str(&texto)
        .unwrap_or_else(|e| panic!("{} não é um YAML válido: {e}", caminho.display()));
    let mut chaves = BTreeSet::new();
    achatar("", &valor, &mut chaves);
    chaves
}

fn fontes(dir: &Path, saida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        if caminho.is_dir() {
            fontes(&caminho, saida);
        } else if caminho.extension().and_then(|e| e.to_str()) == Some("rs") {
            saida.push(caminho);
        }
    }
    saida.sort();
}

/// Toda chave `captura.algo` escrita por extenso entre aspas no código (em `t!("...")` ou como texto devolvido
/// por uma função que depois vai para o `t!`). Chave montada em tempo de execução não dá para conferir aqui.
fn chaves_usadas() -> BTreeSet<String> {
    let mut arquivos = Vec::new();
    fontes(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut arquivos,
    );
    let mut usadas = BTreeSet::new();
    for caminho in arquivos {
        // Este arquivo cita chaves de mentira para provar que sabe ler.
        if caminho.file_name().and_then(|n| n.to_str()) == Some("testes_i18n.rs") {
            continue;
        }
        let texto = std::fs::read_to_string(&caminho).expect("ler fonte");
        for linha in texto.lines() {
            if linha.trim_start().starts_with("//") {
                continue;
            }
            let mut resto = linha;
            while let Some(pos) = resto.find("\"captura.") {
                let depois = &resto[pos + 1..];
                let nome: String = depois
                    .chars()
                    .take_while(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.')
                    })
                    .collect();
                if depois[nome.len()..].starts_with('"') {
                    usadas.insert(nome);
                }
                resto = depois;
            }
        }
    }
    usadas
}

#[test]
fn todo_texto_pedido_no_codigo_existe_nos_dois_idiomas() {
    let usadas = chaves_usadas();
    assert!(
        usadas.len() > 40,
        "o leitor de fontes achou só {} chaves; ele quebrou",
        usadas.len()
    );
    for idioma in ["pt", "en"] {
        let dicionario = chaves_do_dicionario(idioma);
        let faltando: Vec<&String> = usadas.iter().filter(|k| !dicionario.contains(*k)).collect();
        assert!(
            faltando.is_empty(),
            "chaves usadas e sem texto em {idioma}: {faltando:?}"
        );
    }
}

#[test]
fn nenhum_texto_do_dicionario_ficou_sem_uso() {
    let usadas = chaves_usadas();
    for idioma in ["pt", "en"] {
        let sobrando: Vec<String> = chaves_do_dicionario(idioma)
            .into_iter()
            .filter(|k| !usadas.contains(k))
            .collect();
        assert!(
            sobrando.is_empty(),
            "textos de {idioma} que nenhum código pede (apague ou use): {sobrando:?}"
        );
    }
}

#[test]
fn o_dicionario_tem_as_mesmas_chaves_nos_dois_idiomas() {
    assert_eq!(chaves_do_dicionario("pt"), chaves_do_dicionario("en"));
}
