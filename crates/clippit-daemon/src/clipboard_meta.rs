//! Grava metadados ricos após nova entrada no histórico (C5).

use clippit_core::privacy::FonteCopiaLeitor;
use clippit_core::{ClipboardMetaInsert, HistoryConfig, HistoryManager};

use crate::x11_selection::{ClipboardX11Extras, LiveSelectionTargets};

pub fn gravar_meta_entrada(
    manager: &HistoryManager,
    entry_id: i64,
    fonte: &mut FonteCopiaLeitor,
    targets: &LiveSelectionTargets,
    history_cfg: &HistoryConfig,
) {
    let extras: ClipboardX11Extras =
        targets.fetch_for_meta(history_cfg.store_html, history_cfg.store_html);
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
    if let Err(e) = manager.insert_meta(entry_id, &meta) {
        tracing::warn!("Não gravei metadados do histórico: {}", e);
    }
}
