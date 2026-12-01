//! Lançador: o que ele procura. O guia com todas as funcionalidades abre a partir daqui.

use super::kit::linhas::{grupo, linha_liga_conf, linha_link};
use super::kit::{Destino, Pagina};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

pub fn create_page() -> gtk::Widget {
    let procura = grupo(
        &t!("dash.lancador.procura_titulo"),
        Some(&t!("dash.lancador.procura_desc")),
    );
    procura.add(&linha_liga_conf(
        &t!("dash.lancador.devtools_titulo"),
        &t!("dash.lancador.devtools_desc"),
        "devtools",
        true,
    ));
    procura.add(&linha_liga_conf(
        &t!("dash.lancador.navegador_busca_titulo"),
        &t!("dash.lancador.navegador_busca_desc"),
        "navegador_busca",
        false,
    ));
    procura.add(&linha_liga_conf(
        &t!("dash.lancador.navegador_historico_titulo"),
        &t!("dash.lancador.navegador_historico_desc"),
        "navegador_historico",
        false,
    ));

    let ajuda = grupo(&t!("dash.lancador.ajuda_grupo"), None);
    ajuda.add(&linha_link(
        &t!("dash.nav.guia"),
        &t!("dash.lancador.guia_desc"),
        Destino::LancadorGuia,
    ));
    ajuda.add(&linha_link(
        &t!("dash.lancador.atalhos_titulo"),
        &t!("dash.lancador.atalhos_desc"),
        Destino::Atalhos,
    ));

    Pagina::nova().com(&procura).com(&ajuda).construir()
}
