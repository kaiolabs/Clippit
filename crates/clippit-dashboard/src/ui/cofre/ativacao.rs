//! Interruptor do cofre no lançador.

use crate::ui::kit::linhas::linha_liga_conf;
use libadwaita as adw;
use rust_i18n::t;

/// Linha dentro do grupo «Opções», sem repetir o título do grupo de ativação antigo.
pub fn linha_lancador() -> adw::SwitchRow {
    linha_liga_conf(
        &t!("dash.cofre.ativacao_ligar_titulo"),
        &t!("dash.cofre.ativacao_ligar_desc_curta"),
        "cofre",
        true,
    )
}
