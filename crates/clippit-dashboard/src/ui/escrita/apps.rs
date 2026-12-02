//! Subpágina da Escrita: apps em que o corretor não aparece.

use crate::ui::corretor::apps;
use crate::ui::kit::linhas::{botao, grupo_com_acao, Estilo};
use crate::ui::kit::lista::{self, Textos};
use crate::ui::kit::Pagina;
use gtk::prelude::*;
use rust_i18n::t;

pub fn create_page() -> gtk::Widget {
    let escolher = botao(&t!("dash.escrita.apps.adicionar"), Estilo::Normal);
    let grupo = grupo_com_acao(
        &t!("dash.escrita.apps.grupo"),
        Some(&t!("dash.escrita.apps.grupo_desc")),
        &escolher,
    );
    let recarregar = lista::preencher(
        &grupo,
        Textos {
            adicionar: t!("dash.escrita.apps.digitar_titulo").into_owned(),
            vazio_titulo: t!("dash.escrita.apps.vazio_titulo").into_owned(),
            vazio_descricao: t!("dash.escrita.apps.vazio_desc").into_owned(),
            remover: t!("dash.escrita.apps.remover").into_owned(),
        },
        Vec::new(),
        apps::itens,
        apps::adicionar_digitado,
        apps::remover_id,
    );
    escolher.connect_clicked(move |b| apps::escolher_app(b, recarregar.clone()));
    Pagina::nova().com(&grupo).construir()
}
