//! Subpágina da Escrita: apps em que o corretor não aparece.

use crate::ui::corretor::apps;
use crate::ui::kit::linhas::{botao, grupo_com_acao, linha_texto, Estilo};
use crate::ui::kit::Pagina;
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

pub fn create_page() -> gtk::Widget {
    let linhas: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();

    let btn_add = botao(&t!("dash.escrita.apps.adicionar"), Estilo::Normal);

    let titulo_grupo = grupo_com_acao(
        &t!("dash.escrita.apps.grupo"),
        Some(&t!("dash.escrita.apps.grupo_desc")),
        &btn_add,
    );
    let refazer: Rc<dyn Fn()> = {
        let (grupo, linhas) = (titulo_grupo.clone(), linhas.clone());
        Rc::new(move || apps::preencher(&grupo, &linhas))
    };
    btn_add.connect_clicked({
        let refazer = refazer.clone();
        move |b| apps::escolher_app(b, refazer.clone())
    });
    refazer();

    let digitar = linha_texto(&t!("dash.escrita.apps.digitar_titulo"), "", {
        let refazer = refazer.clone();
        move |texto| {
            if texto.trim().is_empty() {
                return;
            }
            apps::adicionar_digitado(texto);
            refazer();
        }
    });

    Pagina::nova().com(&titulo_grupo).com(&digitar).construir()
}
