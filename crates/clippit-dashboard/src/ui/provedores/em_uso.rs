//! Grupo "Funções que usam um provedor": quais funções do Clippit estão com o modelo de uma assinatura, de uma
//! chave de API ou de um servidor, e qual.
//!
//! É só leitura: o modelo de cada função se escolhe na página Inteligência artificial, no botão da linha da
//! função. Aqui a pessoa confere o que sai do computador e chega lá com um clique.

use crate::ui::conf;
use crate::ui::ia::{usos_de_provedor_agora, UsoDeProvedor};
use crate::ui::kit::linhas::{grupo, linha_link};
use crate::ui::kit::nav::Destino;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) struct EmUso {
    pub(super) grupo: adw::PreferencesGroup,
    /// Refaz as linhas; o argumento diz se a nuvem está ligada.
    pub(super) atualizar: Rc<dyn Fn(bool)>,
}

pub(super) fn construir() -> EmUso {
    let grupo = grupo(
        &t!("dash.nuvem.em_uso_titulo"),
        Some(&t!("dash.nuvem.em_uso_desc")),
    );
    let linhas: Rc<RefCell<Vec<gtk::Widget>>> = Rc::new(RefCell::new(Vec::new()));
    let atualizar: Rc<dyn Fn(bool)> = {
        // O grupo guarda a função (pelo sinal `map`): ela só o conhece de longe, para os dois não se prenderem.
        let grupo = grupo.downgrade();
        Rc::new(move |nuvem_ligada| {
            let Some(grupo) = grupo.upgrade() else {
                return;
            };
            for linha in linhas.borrow_mut().drain(..) {
                grupo.remove(&linha);
            }
            for linha in linhas_de(&usos_de_provedor_agora(), nuvem_ligada) {
                grupo.add(&linha);
                linhas.borrow_mut().push(linha.upcast());
            }
        })
    };
    atualizar(conf::get_bool("nuvem", false));
    // Quem troca o modelo de uma função na página Inteligência artificial e volta vê a lista nova.
    grupo.connect_map({
        let atualizar = atualizar.clone();
        move |_| atualizar(conf::get_bool("nuvem", false))
    });
    EmUso { grupo, atualizar }
}

/// Uma linha por função que usa um provedor (ou uma só, dizendo que nenhuma usa). Todas levam à página
/// Inteligência artificial, onde o modelo se troca.
fn linhas_de(usos: &[UsoDeProvedor], nuvem_ligada: bool) -> Vec<adw::ActionRow> {
    if usos.is_empty() {
        return vec![linha_link(
            &t!("dash.nuvem.em_uso_vazio_titulo"),
            &t!("dash.nuvem.em_uso_vazio_desc"),
            Destino::Ia,
        )];
    }
    usos.iter()
        .map(|uso| {
            let modelo = &uso.modelo.completo;
            let subtitulo = if nuvem_ligada {
                modelo.clone()
            } else {
                t!("dash.nuvem.em_uso_parada", modelo = modelo).into()
            };
            linha_link(&uso.funcao.titulo(), &subtitulo, Destino::Ia)
        })
        .collect()
}
