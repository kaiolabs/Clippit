//! Retenção e limpeza do histórico conforme `privacy.*`.

use anyhow::Result;
use clippit_core::privacy::{
    apagar_vetores_historico, ids_fixados_no_banco, podar_vetores_historico,
    vetores_historico_cache_presente,
};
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
    // Mesma regra do daemon: a pasta do histórico nasce 0700, nunca com a máscara padrão do sistema.
    clippit_core::privacy::criar_pasta_privada(&path).ok();
    path.push("history.db");
    path
}

fn abrir_historico() -> Result<HistoryManager> {
    let cfg = Config::load().unwrap_or_default();
    HistoryManager::new(database_path(), cfg.general.max_history_items)
}

/// Alinha o cache de vetores com os ids ainda presentes no histórico.
pub fn reconciliar_vetores_derivados() -> Result<()> {
    if !vetores_historico_cache_presente() {
        return Ok(());
    }
    let manager = abrir_historico()?;
    let ids = manager.all_ids()?;
    if let Some(removidos) = podar_vetores_historico(&ids) {
        if removidos > 0 {
            info!(
                "Vetores da busca por significado: {} entradas removidas do cache",
                removidos
            );
        }
    }
    Ok(())
}

/// Remove entradas mais velhas que `auto_delete_days` (fixados preservados).
pub fn aplicar_auto_delete() -> Result<()> {
    let cfg = Config::load().unwrap_or_default();
    let dias = cfg.privacy.auto_delete_days;
    if dias > 0 {
        let fixados = ids_fixados_no_banco();
        let manager = abrir_historico()?;
        let n = manager.delete_older_than(dias, &fixados)?;
        if n > 0 {
            info!(
                "Retenção automática: {} itens removidos (mais velhos que {} dias)",
                n, dias
            );
        }
    }
    reconciliar_vetores_derivados()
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

#[cfg(test)]
mod tests {
    use super::*;
    use clippit_core::privacy::{criar_pasta_privada, escrever_arquivo_privado};
    use clippit_core::types::ClipboardEntry;
    use std::fs;
    use std::path::PathBuf;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn base() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "clippit-retention-{}-{}",
            file!(),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn reconciliar_poda_com_ids_do_banco() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = base();
        let data = root.join("share");
        let aprend = root.join("aprend");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&aprend).unwrap();
        let db = data.join("clippit").join("history.db");
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        let prev_data = std::env::var_os("XDG_DATA_HOME");
        let prev_aprend = std::env::var_os("CLIPPIT_APRENDIZADO");
        std::env::set_var("XDG_DATA_HOME", &data);
        std::env::set_var("CLIPPIT_APRENDIZADO", &aprend);
        let _rest = RestoreEnv::new(prev_data, prev_aprend);

        let mut mgr = HistoryManager::new(db.clone(), 1000).unwrap();
        let id1 = mgr
            .add_entry(ClipboardEntry::new_text("um".into()))
            .unwrap()
            .unwrap();
        let id2 = mgr
            .add_entry(ClipboardEntry::new_text("dois".into()))
            .unwrap()
            .unwrap();
        criar_pasta_privada(&aprend).unwrap();
        let cache = aprend.join("vetores-historico.json");
        let corpo = format!(r#"{{"{id1}":{{"h":"a","v":[1]}},"{id2}":{{"h":"b","v":[2]}}}}"#);
        escrever_arquivo_privado(&cache, corpo.as_bytes()).unwrap();
        reconciliar_vetores_derivados().unwrap();
        let restante = fs::read_to_string(&cache).unwrap();
        assert!(restante.contains(&format!("\"{id1}\"")));
        assert!(restante.contains(&format!("\"{id2}\"")));
        mgr.delete_by_id(id2).unwrap();
        reconciliar_vetores_derivados().unwrap();
        let restante = fs::read_to_string(&cache).unwrap();
        assert!(!restante.contains(&format!("\"{id2}\"")));
        assert!(restante.contains(&format!("\"{id1}\"")));

        let _ = fs::remove_dir_all(&root);
    }

    struct RestoreEnv {
        data: Option<std::ffi::OsString>,
        aprend: Option<std::ffi::OsString>,
    }

    impl RestoreEnv {
        fn new(data: Option<std::ffi::OsString>, aprend: Option<std::ffi::OsString>) -> Self {
            Self { data, aprend }
        }
    }

    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            match &self.data {
                Some(v) => std::env::set_var("XDG_DATA_HOME", v),
                None => std::env::remove_var("XDG_DATA_HOME"),
            }
            match &self.aprend {
                Some(v) => std::env::set_var("CLIPPIT_APRENDIZADO", v),
                None => std::env::remove_var("CLIPPIT_APRENDIZADO"),
            }
        }
    }
}
