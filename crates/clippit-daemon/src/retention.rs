//! Retenção e limpeza do histórico conforme `privacy.*`.

use anyhow::Result;
use clippit_core::privacy::{apagar_vetores_historico, ids_fixados_no_banco};
use clippit_core::{Config, HistoryManager};
use std::path::PathBuf;
use tracing::info;

pub fn database_path() -> PathBuf {
    if let Ok(cfg) = Config::load() {
        if let Some(ref p) = cfg.advanced.database_path {
            return PathBuf::from(p);
        }
    }
    let mut path = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push("clippit");
    std::fs::create_dir_all(&path).ok();
    path.push("history.db");
    path
}

fn abrir_historico() -> Result<HistoryManager> {
    let cfg = Config::load().unwrap_or_default();
    HistoryManager::new(database_path(), cfg.general.max_history_items)
}

/// Remove entradas mais velhas que `auto_delete_days` (fixados preservados).
pub fn aplicar_auto_delete() -> Result<()> {
    let cfg = Config::load().unwrap_or_default();
    let dias = cfg.privacy.auto_delete_days;
    if dias == 0 {
        return Ok(());
    }
    let fixados = ids_fixados_no_banco();
    let manager = abrir_historico()?;
    let n = manager.delete_older_than(dias, &fixados)?;
    if n > 0 {
        info!(
            "Retenção automática: {} itens removidos (mais velhos que {} dias)",
            n, dias
        );
    }
    Ok(())
}

/// Apaga todo o histórico não fixado (logout / SIGTERM com `clear_on_exit`).
pub fn limpar_historico_nao_fixado() -> Result<()> {
    let cfg = Config::load().unwrap_or_default();
    if !cfg.privacy.clear_on_exit {
        return Ok(());
    }
    let fixados = ids_fixados_no_banco();
    let manager = abrir_historico()?;
    let n = manager.clear_except(&fixados)?;
    info!(
        "Histórico limpo ao sair: {} itens removidos (fixados preservados)",
        n
    );
    if n > 0 && apagar_vetores_historico() {
        info!("Vetores da busca por significado apagados junto com o histórico");
    }
    Ok(())
}
