//! Garante que todo texto do painel existe em português e em inglês: nenhum lado fica para trás, nenhuma chave
//! usada no código some do dicionário e duas áreas não definem a mesma chave por engano.

use serde_yaml::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn raiz_locales() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../clippit-core/locales")
}

fn listar(dir: &Path, extensao: &str, saida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        if caminho.is_dir() {
            listar(&caminho, extensao, saida);
        } else if caminho.extension().and_then(|e| e.to_str()) == Some(extensao) {
            saida.push(caminho);
        }
    }
    saida.sort();
}

fn achatar(prefixo: &str, valor: &Value, saida: &mut Vec<String>) {
    match valor {
        Value::Mapping(mapa) => {
            for (chave, filho) in mapa {
                let Some(chave) = chave.as_str() else {
                    continue;
                };
                if prefixo.is_empty() && chave == "_version" {
                    continue;
                }
                let completa = if prefixo.is_empty() {
                    chave.to_string()
                } else {
                    format!("{prefixo}.{chave}")
                };
                achatar(&completa, filho, saida);
            }
        }
        _ => saida.push(prefixo.to_string()),
    }
}

/// Todas as chaves de um idioma e o arquivo que definiu cada uma. O idioma é a última parte do nome do
/// arquivo (`ia.pt.yml` e `pt.yml` são "pt"), como na rust-i18n.
fn chaves(idioma: &str) -> BTreeMap<String, PathBuf> {
    let mut arquivos = Vec::new();
    listar(&raiz_locales(), "yml", &mut arquivos);
    let mut saida: BTreeMap<String, PathBuf> = BTreeMap::new();
    for caminho in arquivos {
        let nome = caminho.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if nome.rsplit('.').next() != Some(idioma) {
            continue;
        }
        let texto = std::fs::read_to_string(&caminho).expect("ler arquivo de tradução");
        let valor: Value = serde_yaml::from_str(&texto)
            .unwrap_or_else(|e| panic!("{} não é um YAML válido: {e}", caminho.display()));
        let mut achadas = Vec::new();
        achatar("", &valor, &mut achadas);
        for chave in achadas {
            if let Some(outro) = saida.insert(chave.clone(), caminho.clone()) {
                panic!(
                    "a chave `{chave}` está em {} e em {}: cada chave tem um dono só",
                    outro.display(),
                    caminho.display()
                );
            }
        }
    }
    saida
}

/// As chaves que o código do painel pede, com o arquivo de origem. Só conta `t!("chave")` com a chave escrita
/// por extenso; uma chave montada em tempo de execução não dá para conferir aqui, então evite.
fn chaves_usadas() -> BTreeMap<String, PathBuf> {
    let mut fontes = Vec::new();
    listar(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        "rs",
        &mut fontes,
    );
    let mut saida = BTreeMap::new();
    for caminho in fontes {
        // Os testes citam chaves de mentira (`t!("dash.ia.x")`) para provar que sabem ler.
        if matches!(
            caminho.file_name().and_then(|n| n.to_str()),
            Some("testes_i18n.rs" | "testes_padrao.rs")
        ) {
            continue;
        }
        let texto = std::fs::read_to_string(&caminho).expect("ler fonte");
        for linha in texto.lines() {
            if linha.trim_start().starts_with("//") {
                continue;
            }
            let mut resto = linha;
            while let Some(pos) = resto.find("t!(\"") {
                let antes = resto[..pos].chars().next_back();
                let depois = &resto[pos + 4..];
                resto = depois;
                // `format!("`, `assert!("` e companhia terminam em `t!("` mas não são traduções.
                if antes.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                if let Some(fim) = depois.find('"') {
                    saida.insert(depois[..fim].to_string(), caminho.clone());
                }
            }
        }
    }
    saida
}

#[test]
fn portugues_e_ingles_tem_as_mesmas_chaves() {
    let pt = chaves("pt");
    let en = chaves("en");
    let so_pt: Vec<_> = pt.keys().filter(|k| !en.contains_key(*k)).collect();
    let so_en: Vec<_> = en.keys().filter(|k| !pt.contains_key(*k)).collect();
    assert!(
        so_pt.is_empty() && so_en.is_empty(),
        "faltam em inglês: {so_pt:?}\nfaltam em português: {so_en:?}"
    );
}

#[test]
fn todo_texto_pedido_no_codigo_existe_nos_dois_idiomas() {
    let pt = chaves("pt");
    let en = chaves("en");
    let usadas = chaves_usadas();
    assert!(
        usadas.len() > 20,
        "o leitor de fontes achou só {} chaves; ele quebrou",
        usadas.len()
    );
    let faltando: BTreeSet<String> = usadas
        .iter()
        .filter(|(k, _)| !pt.contains_key(*k) || !en.contains_key(*k))
        .map(|(k, f)| format!("{k} ({})", f.display()))
        .collect();
    assert!(
        faltando.is_empty(),
        "chaves usadas sem tradução nos dois idiomas:\n{}",
        faltando.into_iter().collect::<Vec<_>>().join("\n")
    );
}
