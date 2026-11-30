//! Grava metadados ricos após nova entrada no histórico (C5).

use std::sync::Mutex;

use clippit_core::privacy::FonteCopiaLeitor;
use clippit_core::{ClipboardMetaInsert, HistoryConfig, HistoryManager};

use crate::x11_selection::{ClipboardX11Extras, LiveSelectionTargets};

/// Junta o que dá para saber sobre a cópia: formatos, HTML e arquivos (lidos do dono da seleção via X11) e o app
/// de origem (contrato C1). Não mexe no histórico: pode demorar, e quem chama não deve segurar o cadeado dele.
fn coletar_meta(
    fonte: &mut FonteCopiaLeitor,
    targets: &LiveSelectionTargets,
    history_cfg: &HistoryConfig,
) -> ClipboardMetaInsert {
    let extras: ClipboardX11Extras = targets.fetch_for_meta(history_cfg.store_html, true);
    let mut meta = ClipboardMetaInsert {
        formats: extras.formats,
        files: extras.files.clone(),
        html: if history_cfg.store_html {
            extras.html
        } else {
            None
        },
        ..Default::default()
    };
    if let Some(ev) = fonte.ler_recente() {
        if !ev.proprio {
            if !ev.app_id.is_empty() {
                meta.source_app_id = Some(ev.app_id);
            }
            if !ev.wm_class.is_empty() {
                meta.source_wm_class = Some(ev.wm_class);
            }
            if history_cfg.store_source_title && !ev.titulo.is_empty() {
                let t: String = ev.titulo.chars().take(120).collect();
                meta.source_title = Some(t);
            }
        }
    }
    meta
}

/// Coleta os metadados da entrada recém-salva e grava no histórico.
///
/// A coleta lê o clipboard por X11 e pode levar mais de um segundo se o app dono da seleção demorar a
/// responder (até 400 ms por leitura). O cadeado do histórico é o mesmo do IPC (busca do popup, painel,
/// apagar…), então ele só é tomado DEPOIS da coleta, para a gravação rápida.
pub fn gravar_meta_entrada(
    historico: &Mutex<HistoryManager>,
    entry_id: i64,
    fonte: &mut FonteCopiaLeitor,
    targets: &LiveSelectionTargets,
    history_cfg: &HistoryConfig,
) {
    gravar_depois_de_coletar(historico, entry_id, || {
        coletar_meta(fonte, targets, history_cfg)
    });
}

/// A regra em si, separada para ser testada sem X11: `coletar` roda sem o cadeado do histórico.
fn gravar_depois_de_coletar(
    historico: &Mutex<HistoryManager>,
    entry_id: i64,
    coletar: impl FnOnce() -> ClipboardMetaInsert,
) {
    let meta = coletar();
    let Ok(manager) = historico.lock() else {
        tracing::warn!("Não gravei metadados do histórico: cadeado do histórico envenenado");
        return;
    };
    if let Err(e) = manager.insert_meta(entry_id, &meta) {
        tracing::warn!("Não gravei metadados do histórico: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clippit_core::ClipboardEntry;

    fn historico_com_uma_entrada() -> (Mutex<HistoryManager>, i64) {
        let mut manager = HistoryManager::new_in_memory(100).unwrap();
        let id = manager
            .add_entry(ClipboardEntry::new_text("texto de teste".to_string()))
            .unwrap()
            .expect("entrada nova");
        (Mutex::new(manager), id)
    }

    #[test]
    fn a_coleta_roda_sem_o_cadeado_do_historico() {
        let (historico, id) = historico_com_uma_entrada();
        let mut cadeado_livre_na_coleta = false;
        gravar_depois_de_coletar(&historico, id, || {
            // Com o cadeado preso aqui, o IPC do painel/popup ficaria parado durante a leitura X11.
            cadeado_livre_na_coleta = historico.try_lock().is_ok();
            ClipboardMetaInsert {
                source_app_id: Some("org.exemplo.App".to_string()),
                formats: vec!["text/plain".to_string()],
                ..Default::default()
            }
        });
        assert!(
            cadeado_livre_na_coleta,
            "o cadeado do histórico estava preso durante a coleta"
        );

        let manager = historico.lock().unwrap();
        let meta = manager.get_meta(id).unwrap().expect("meta gravada");
        assert_eq!(meta.source_app_id.as_deref(), Some("org.exemplo.App"));
    }

    #[test]
    fn cadeado_envenenado_nao_derruba_o_monitor() {
        let (historico, id) = historico_com_uma_entrada();
        let historico = std::sync::Arc::new(historico);
        let outro = std::sync::Arc::clone(&historico);
        let _ = std::thread::spawn(move || {
            let _preso = outro.lock().unwrap();
            panic!("envenena o cadeado de propósito");
        })
        .join();
        assert!(
            historico.lock().is_err(),
            "o teste precisa de um cadeado envenenado"
        );
        gravar_depois_de_coletar(&historico, id, ClipboardMetaInsert::default);
    }
}
