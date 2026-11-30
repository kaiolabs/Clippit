//! IDs de histórico com cópia fixada (`fixados.json`).

use super::permissoes::{criar_pasta_privada, escrever_arquivo_privado};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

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

fn fixados_dir() -> PathBuf {
    let mut data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    data.push("clippit");
    data.push("fixados");
    data
}

/// Fixa no lançador uma entrada de texto já gravada no histórico (`origem_id` = id do SQLite).
pub fn fixar_texto_do_historico(id: i64, texto: &str, quando_iso: &str) -> io::Result<()> {
    let path = fixados_path();
    let pins: Vec<Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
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
    let trecho = if texto.len() > 20_000 {
        &texto[..20_000]
    } else {
        texto
    };
    pins.insert(
        0,
        json!({
            "id": pid,
            "origem_id": id,
            "tipo": "text",
            "texto": trecho,
            "ocr": "",
            "imagem": "",
            "quando": quando_iso,
            "formato": "texto",
        }),
    );
    if let Some(parent) = path.parent() {
        criar_pasta_privada(parent)?;
    }
    let _ = criar_pasta_privada(&fixados_dir());
    let body = serde_json::to_string(&pins).map_err(io::Error::other)?;
    escrever_arquivo_privado(&path, body.as_bytes())?;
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
    fn json_invalido_vira_vazio() {
        assert!(ids_de_json("não é json").is_empty());
        assert!(ids_de_json(r#"{"id":"p1"}"#).is_empty());
    }
}
