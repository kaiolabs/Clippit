//! As barras e a caixa de texto que ficam junto da seleção. Aqui só se montam os widgets; quem decide onde
//! ficam e o que cada botão faz é a sessão.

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

/// A caixa onde se digita um texto da anotação: o campo e o botão que confirma.
pub struct CaixaDeTexto {
    pub raiz: gtk::Box,
    pub vista: gtk::TextView,
    pub confirmar: gtk::Button,
}

pub fn caixa_de_texto() -> CaixaDeTexto {
    let vista = gtk::TextView::builder()
        .css_classes(["captura-texto"])
        .wrap_mode(gtk::WrapMode::None)
        .accepts_tab(false)
        .left_margin(0)
        .right_margin(0)
        .top_margin(0)
        .bottom_margin(0)
        .valign(gtk::Align::Start)
        .build();
    let confirmar = icone::botao(Icone::Confirmar, &t!("captura.acao_confirmar_texto"));
    confirmar.add_css_class("captura-texto-ok");
    confirmar.set_valign(gtk::Align::Start);
    let raiz = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .visible(false)
        .build();
    raiz.append(&vista);
    raiz.append(&confirmar);
    CaixaDeTexto {
        raiz,
        vista,
        confirmar,
    }
}
