//! O interruptor que liga o cofre no lançador.

use crate::ui::kit::linhas::{grupo, linha_liga_conf};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

pub fn grupo_ativacao() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.cofre.ativacao_titulo"),
        Some(&t!("dash.cofre.ativacao_desc")),
    );
    g.add(&linha_liga_conf(
        &t!("dash.cofre.ativacao_ligar_titulo"),
        &t!("dash.cofre.ativacao_ligar_desc"),
        "cofre",
        true,
    ));
    g
}
