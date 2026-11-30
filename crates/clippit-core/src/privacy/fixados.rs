//! IDs de histórico com cópia fixada (`fixados.json`).

use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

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
