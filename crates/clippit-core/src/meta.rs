//! Metadados ricos por entrada do histórico (contrato C5).

use serde::{Deserialize, Serialize};

/// Metadados lidos do banco para uma entrada.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClipboardMeta {
    pub source_app_id: Option<String>,
    pub source_wm_class: Option<String>,
    pub source_title: Option<String>,
    pub formats: Vec<String>,
    pub files: Vec<String>,
    pub html: Option<String>,
}

/// Dados para gravar após inserir em `clipboard_history`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardMetaInsert {
    pub source_app_id: Option<String>,
    pub source_wm_class: Option<String>,
    pub source_title: Option<String>,
    pub formats: Vec<String>,
    pub files: Vec<String>,
    pub html: Option<String>,
}
