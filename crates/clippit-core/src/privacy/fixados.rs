//! IDs de histórico com cópia fixada (`fixados.json`).

use super::permissoes::{criar_pasta_privada, escrever_arquivo_privado_atomico};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Quanto do texto de uma entrada fica no `fixados.json` (em bytes).
const MAX_BYTES_TEXTO_FIXADO: usize = 20_000;

fn fixados_path() -> PathBuf {
    let mut data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    data.push("clippit");
    data.push("fixados.json");
    data
}

/// Id da linha do SQLite de onde veio o fixado.
///
/// Hoje fica em `origem_id`; fixados antigos guardavam o número em `origem`, que agora é o objeto
/// com a fonte da cópia (app, título) e, nesse caso, não conta.
fn id_no_banco(item: &Value) -> Option<i64> {
    item.get("origem_id")
        .and_then(Value::as_i64)
        .or_else(|| item.get("origem").and_then(Value::as_i64))
}

fn ids_de_json(raw: &str) -> HashSet<i64> {
    // Um item estranho não derruba os demais: sem os ids, o "limpar histórico" apagaria os fixados.
    let items: Vec<Value> = serde_json::from_str(raw).unwrap_or_default();
    items.iter().filter_map(id_no_banco).collect()
}

/// IDs de linhas do SQLite que têm cópia fixada (campo `origem_id`, ou `origem` nos arquivos antigos).
pub fn ids_fixados_no_banco() -> HashSet<i64> {
    match std::fs::read_to_string(fixados_path()) {
        Ok(raw) => ids_de_json(&raw),
        Err(_) => HashSet::new(),
    }
}

/// Um fixado de texto (o que o cofre precisa para sugerir e mover segredos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixadoTexto {
    /// Id do fixado (`p<número>`), o mesmo que `clippit-busca` usa.
    pub id: String,
    pub texto: String,
    /// Linha do histórico de onde ele veio, se souber.
    pub origem_id: Option<i64>,
}

fn fixados_de_texto_em(raw: &str) -> Vec<FixadoTexto> {
    let items: Vec<Value> = serde_json::from_str(raw).unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(Value::as_str)?;
            let texto = item.get("texto").and_then(Value::as_str)?;
            // Imagem fixada guarda o texto do OCR em `ocr`, não em `texto`; só texto de verdade entra.
            let tipo = item.get("tipo").and_then(Value::as_str).unwrap_or("text");
            if tipo != "text" || texto.trim().is_empty() {
                return None;
            }
            Some(FixadoTexto {
                id: id.to_string(),
                texto: texto.to_string(),
                origem_id: id_no_banco(item),
            })
        })
        .collect()
}

/// Fixados que são texto, na ordem do arquivo (`fixados.json`).
pub fn fixados_de_texto() -> Vec<FixadoTexto> {
    match std::fs::read_to_string(fixados_path()) {
        Ok(raw) => fixados_de_texto_em(&raw),
        Err(_) => Vec::new(),
    }
}

fn fixados_dir() -> PathBuf {
    let mut data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    data.push("clippit");
    data.push("fixados");
    data
}

/// Corta o texto em no máximo `max` bytes, sempre numa fronteira de caractere (cortar no meio de um `é` ou de
/// um emoji dá pânico em `&texto[..max]`).
fn truncar_em_bytes(texto: &str, max: usize) -> &str {
    if texto.len() <= max {
        return texto;
    }
    let mut fim = max;
    while !texto.is_char_boundary(fim) {
        fim -= 1;
    }
    &texto[..fim]
}

/// Lê a lista de fixados. Arquivo ausente ou vazio é lista vazia; arquivo que existe mas não é uma lista JSON
/// é erro: quem grava por cima de um arquivo que não entendeu apaga os fixados que a pessoa tinha.
fn ler_fixados(path: &Path) -> io::Result<Vec<Value>> {
    match std::fs::read_to_string(path) {
        Ok(raw) if raw.trim().is_empty() => Ok(Vec::new()),
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("fixados.json ilegível, não vou sobrescrever: {e}"),
            )
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Fixa no lançador uma entrada de texto já gravada no histórico (`origem_id` = id do SQLite).
pub fn fixar_texto_do_historico(id: i64, texto: &str, quando_iso: &str) -> io::Result<()> {
    fixar_texto_em(&fixados_path(), &fixados_dir(), id, texto, quando_iso)
}

fn fixar_texto_em(
    path: &Path,
    pasta_imagens: &Path,
    id: i64,
    texto: &str,
    quando_iso: &str,
) -> io::Result<()> {
    let pins = ler_fixados(path)?;
    let mut pins: Vec<Value> = pins
        .into_iter()
        .filter(|p| p.get("origem_id").and_then(Value::as_i64) != Some(id))
        .collect();
    let pid = format!(
        "p{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    pins.insert(
        0,
        json!({
            "id": pid,
            "origem_id": id,
            "tipo": "text",
            "texto": truncar_em_bytes(texto, MAX_BYTES_TEXTO_FIXADO),
            "ocr": "",
            "imagem": "",
            "quando": quando_iso,
            "formato": "texto",
        }),
    );
    if let Some(parent) = path.parent() {
        criar_pasta_privada(parent)?;
    }
    let _ = criar_pasta_privada(pasta_imagens);
    let body = serde_json::to_string(&pins).map_err(io::Error::other)?;
    escrever_arquivo_privado_atomico(path, body.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_origem_id_mesmo_com_origem_como_objeto() {
        let raw = r#"[{"id":"p1","origem_id":7,"origem":{"app_id":"org.mozilla.firefox","app":"Firefox"}}]"#;
        assert_eq!(ids_de_json(raw), HashSet::from([7]));
    }

    #[test]
    fn le_fixados_antigos_com_origem_numerica() {
        let raw = r#"[{"id":"p1","origem":12},{"id":"p2","origem":3}]"#;
        assert_eq!(ids_de_json(raw), HashSet::from([12, 3]));
    }

    #[test]
    fn origem_objeto_sem_id_nao_conta() {
        let raw = r#"[{"id":"p1","origem":{"app_id":"x"}}]"#;
        assert!(ids_de_json(raw).is_empty());
    }

    #[test]
    fn item_estranho_nao_derruba_os_outros() {
        let raw = r#"[{"id":"p1","origem_id":1},"lixo",{"id":"p3","origem_id":"texto"},{"id":"p4","origem_id":4}]"#;
        assert_eq!(ids_de_json(raw), HashSet::from([1, 4]));
    }

    #[test]
    fn fixados_de_texto_ignora_imagem_e_itens_estranhos() {
        let raw = r#"[
            {"id":"p1","tipo":"text","texto":"um segredo","origem_id":7},
            {"id":"p2","tipo":"image","texto":"","ocr":"texto do ocr"},
            {"id":"p3","texto":"sem tipo conta como texto"},
            {"id":"p4","tipo":"text","texto":"   "},
            "lixo",
            {"tipo":"text","texto":"sem id"},
            {"id":"p6","tipo":"text","texto":"antigo","origem":12}
        ]"#;
        let itens = fixados_de_texto_em(raw);
        let ids: Vec<&str> = itens.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["p1", "p3", "p6"]);
        assert_eq!(itens[0].origem_id, Some(7));
        assert_eq!(itens[1].origem_id, None);
        assert_eq!(itens[2].origem_id, Some(12));
        assert!(fixados_de_texto_em("não é json").is_empty());
    }

    #[test]
    fn json_invalido_vira_vazio() {
        assert!(ids_de_json("não é json").is_empty());
        assert!(ids_de_json(r#"{"id":"p1"}"#).is_empty());
    }

    fn pasta_temporaria(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "clippit-fixados-{nome}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn fixar(pasta: &Path, id: i64, texto: &str) -> io::Result<()> {
        fixar_texto_em(
            &pasta.join("fixados.json"),
            &pasta.join("fixados"),
            id,
            texto,
            "2026-01-01T00:00:00Z",
        )
    }

    fn ler(pasta: &Path) -> Vec<Value> {
        serde_json::from_str(&std::fs::read_to_string(pasta.join("fixados.json")).unwrap()).unwrap()
    }

    #[test]
    fn truncar_nunca_corta_no_meio_de_um_caractere() {
        // '€' tem 3 bytes: 20_000 não é fronteira (20_000 % 3 == 2).
        let texto = "€".repeat(10_000);
        let curto = truncar_em_bytes(&texto, MAX_BYTES_TEXTO_FIXADO);
        assert_eq!(curto.len(), 19_998);
        assert!(curto.chars().all(|c| c == '€'));
        // Emoji de 4 bytes e texto que cabe inteiro.
        let emoji = "🙂".repeat(6_000);
        assert_eq!(
            truncar_em_bytes(&emoji, MAX_BYTES_TEXTO_FIXADO).len(),
            20_000
        );
        assert_eq!(truncar_em_bytes("curto", MAX_BYTES_TEXTO_FIXADO), "curto");
        assert_eq!(truncar_em_bytes("ação", 2), "a");
        assert_eq!(truncar_em_bytes("ação", 0), "");
    }

    #[test]
    fn fixar_texto_longo_com_acentos_nao_da_panico() {
        let pasta = pasta_temporaria("longo");
        fixar(&pasta, 7, &"€".repeat(10_000)).unwrap();
        let pins = ler(&pasta);
        assert_eq!(pins.len(), 1);
        assert_eq!(pins[0]["origem_id"], 7);
        assert_eq!(pins[0]["texto"].as_str().unwrap().len(), 19_998);
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn fixar_o_mesmo_id_de_novo_troca_o_item_e_mantem_os_outros() {
        let pasta = pasta_temporaria("troca");
        fixar(&pasta, 1, "primeiro").unwrap();
        fixar(&pasta, 2, "segundo").unwrap();
        fixar(&pasta, 1, "primeiro de novo").unwrap();
        let pins = ler(&pasta);
        assert_eq!(pins.len(), 2);
        assert_eq!(pins[0]["texto"], "primeiro de novo");
        assert_eq!(pins[1]["texto"], "segundo");
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn arquivo_que_nao_e_lista_nao_e_sobrescrito() {
        let pasta = pasta_temporaria("corrompido");
        let caminho = pasta.join("fixados.json");
        for conteudo in ["[{\"id\":\"p1\"", "{\"id\":\"p1\"}", "lixo"] {
            std::fs::write(&caminho, conteudo).unwrap();
            let erro = fixar(&pasta, 3, "novo").unwrap_err();
            assert_eq!(erro.kind(), io::ErrorKind::InvalidData, "{conteudo}");
            assert_eq!(
                std::fs::read_to_string(&caminho).unwrap(),
                conteudo,
                "o arquivo que não deu para ler não pode ser apagado"
            );
        }
        // Vazio e ausente são listas vazias.
        std::fs::write(&caminho, "  \n").unwrap();
        fixar(&pasta, 3, "novo").unwrap();
        assert_eq!(ler(&pasta).len(), 1);
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[cfg(unix)]
    #[test]
    fn grava_fechado_e_sem_temporario_sobrando() {
        use std::os::unix::fs::PermissionsExt;
        let pasta = pasta_temporaria("modo");
        fixar(&pasta, 1, "a").unwrap();
        let modo = std::fs::metadata(pasta.join("fixados.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(modo, 0o600);
        let nomes: Vec<String> = std::fs::read_dir(&pasta)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(nomes.iter().all(|n| !n.contains(".tmp")), "{nomes:?}");
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
