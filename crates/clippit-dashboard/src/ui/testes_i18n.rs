//! Garante que todo texto do painel existe em português e em inglês: nenhum lado fica para trás, nenhuma chave
//! usada no código some do dicionário e duas áreas não definem a mesma chave por engano.

use rust_i18n::t;
use serde_yaml::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Roda `corpo` com o idioma fixo. O idioma da rust-i18n é global e os testes rodam juntos: sem isto, dois
/// testes com idiomas diferentes se atrapalhariam. Todo teste que confere o texto que o usuário lê passa por aqui.
pub(crate) fn com_idioma<R>(idioma: &str, corpo: impl FnOnce() -> R) -> R {
    static TRAVA: Mutex<()> = Mutex::new(());
    struct Restaura(String);
    impl Drop for Restaura {
        fn drop(&mut self) {
            rust_i18n::set_locale(&self.0);
        }
    }
    let _guarda = TRAVA.lock().unwrap_or_else(|e| e.into_inner());
    let _restaura = Restaura(rust_i18n::locale().to_string());
    rust_i18n::set_locale(idioma);
    corpo()
}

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

/// Os textos de um idioma, por chave (só as folhas que são texto).
fn textos(idioma: &str) -> BTreeMap<String, String> {
    fn descer(prefixo: &str, valor: &Value, saida: &mut BTreeMap<String, String>) {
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
                    descer(&completa, filho, saida);
                }
            }
            Value::String(texto) => {
                saida.insert(prefixo.to_string(), texto.clone());
            }
            _ => {}
        }
    }
    let mut arquivos = Vec::new();
    listar(&raiz_locales(), "yml", &mut arquivos);
    let mut saida = BTreeMap::new();
    for caminho in arquivos {
        let nome = caminho.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if nome.rsplit('.').next() != Some(idioma) {
            continue;
        }
        let texto = std::fs::read_to_string(&caminho).expect("ler arquivo de tradução");
        let valor: Value = serde_yaml::from_str(&texto).expect("YAML válido");
        descer("", &valor, &mut saida);
    }
    saida
}

/// Os parâmetros `%{nome}` de um texto, em ordem alfabética.
fn parametros(texto: &str) -> Vec<String> {
    let mut achados = BTreeSet::new();
    let mut resto = texto;
    while let Some(pos) = resto.find("%{") {
        let depois = &resto[pos + 2..];
        match depois.find('}') {
            Some(fim) => {
                achados.insert(depois[..fim].to_string());
                resto = &depois[fim + 1..];
            }
            None => break,
        }
    }
    achados.into_iter().collect()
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

#[test]
fn portugues_e_ingles_usam_os_mesmos_parametros() {
    let pt = textos("pt");
    let en = textos("en");
    let diferentes: Vec<String> = pt
        .iter()
        .filter_map(|(chave, texto_pt)| {
            let texto_en = en.get(chave)?;
            let (p, e) = (parametros(texto_pt), parametros(texto_en));
            (p != e).then(|| format!("{chave}: pt {p:?} ≠ en {e:?}"))
        })
        .collect();
    assert!(
        diferentes.is_empty(),
        "o texto muda de parâmetros entre os idiomas (%{{nome}} tem que existir nos dois):\n{}",
        diferentes.join("\n")
    );
}

/// Cada arquivo de `locales/dashboard/` é de uma área só: `ia.pt.yml` só define chaves `dash.ia.*` (e `kit.*`
/// vive em `kit.*.yml`). Assim duas pessoas mexendo em áreas diferentes nunca disputam a mesma chave.
#[test]
fn cada_arquivo_so_define_as_chaves_da_sua_area() {
    let pasta = raiz_locales().join("dashboard");
    let mut fora = Vec::new();
    for idioma in ["pt", "en"] {
        for (chave, arquivo) in chaves(idioma) {
            if !arquivo.starts_with(&pasta) {
                continue;
            }
            let nome = arquivo.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let area = nome.split('.').next().unwrap_or("");
            let prefixo = if area == "kit" {
                "kit.".to_string()
            } else {
                format!("dash.{area}.")
            };
            if !chave.starts_with(&prefixo) {
                fora.push(format!(
                    "{chave} (em {}; devia começar com `{prefixo}`)",
                    arquivo.file_name().and_then(|n| n.to_str()).unwrap_or("")
                ));
            }
        }
    }
    assert!(
        fora.is_empty(),
        "chaves fora da área do arquivo:\n{}",
        fora.join("\n")
    );
}

#[test]
fn com_idioma_troca_o_idioma_so_durante_o_corpo() {
    assert_eq!(
        com_idioma("pt", || t!("kit.cancelar").to_string()),
        "Cancelar"
    );
    assert_eq!(
        com_idioma("en", || t!("kit.cancelar").to_string()),
        "Cancel"
    );
}
