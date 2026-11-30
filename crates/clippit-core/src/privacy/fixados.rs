//! IDs de histórico com cópia fixada (`fixados.json`).

use serde::Deserialize;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct Fixado {
    #[serde(default)]
    origem: Option<i64>,
}

fn fixados_path() -> PathBuf {
    let mut data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    data.push("clippit");
    data.push("fixados.json");
    data
}

/// IDs de linhas do SQLite que têm cópia fixada (campo `origem`).
pub fn ids_fixados_no_banco() -> HashSet<i64> {
    let path = fixados_path();
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return HashSet::new(),
    };
    let items: Vec<Fixado> = serde_json::from_str(&raw).unwrap_or_default();
    items.into_iter().filter_map(|p| p.origem).collect()
}
