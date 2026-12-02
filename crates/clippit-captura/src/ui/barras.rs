//! As barras que ficam junto da seleção. Aqui só se montam os widgets; quem decide onde ficam e o que cada
//! botão faz é a sessão.

use super::icone;
use crate::icones::Icone;
use gtk::prelude::*;
use rust_i18n::t;

/// A barra de ações (deitada, embaixo da seleção).
pub struct BarraAcoes {
    pub raiz: gtk::Box,
    pub copiar: gtk::Button,
    pub salvar: gtk::Button,
    pub fechar: gtk::Button,
}

fn caixa(orientacao: gtk::Orientation) -> gtk::Box {
    gtk::Box::builder()
        .orientation(orientacao)
        .css_classes(["captura-barra"])
        .visible(false)
        .build()
}

pub fn barra_acoes() -> BarraAcoes {
    let raiz = caixa(gtk::Orientation::Horizontal);

    let copiar = icone::botao(Icone::Copiar, &t!("captura.acao_copiar"));
    copiar.add_css_class("destaque");
    let salvar = icone::botao(Icone::Salvar, &t!("captura.acao_salvar"));
    let fechar = icone::botao(Icone::Fechar, &t!("captura.acao_fechar"));
    fechar.add_css_class("perigo");

    raiz.append(&copiar);
    raiz.append(&salvar);
    raiz.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    raiz.append(&fechar);

    BarraAcoes {
        raiz,
        copiar,
        salvar,
        fechar,
    }
}
