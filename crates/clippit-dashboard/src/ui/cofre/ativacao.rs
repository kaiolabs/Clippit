//! O interruptor que liga o cofre no lançador. Ficava na tela de Funcionalidades, longe da tela do próprio cofre.

use crate::ui::kit::linhas::{grupo, linha_liga_conf};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

pub fn grupo_ativacao() -> adw::PreferencesGroup {
    let g = grupo(&t!("func.vault_group"), Some(&t!("func.vault_group_desc")));
    g.add(&linha_liga_conf(
        &t!("func.vault_title"),
        &t!("func.vault_desc"),
        "cofre",
        true,
    ));
    g
}
