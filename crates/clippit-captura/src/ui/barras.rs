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
    pub ler_texto: gtk::Button,
    pub esconder: gtk::Button,
    pub perguntar: gtk::Button,
    pub traduzir: gtk::Button,
}

fn caixa(orientacao: gtk::Orientation) -> gtk::Box {
    gtk::Box::builder()
        .orientation(orientacao)
        .css_classes(["captura-barra"])
        .visible(false)
        .build()
}

/// `com_ia`: mostra Ler texto, Esconder dados sensíveis, Perguntar à IA e Traduzir (`captura.ia_acoes`).
pub fn barra_acoes(com_ia: bool) -> BarraAcoes {
    let raiz = caixa(gtk::Orientation::Horizontal);

    let copiar = icone::botao(Icone::Copiar, &t!("captura.acao_copiar"));
    copiar.add_css_class("destaque");
    let salvar = icone::botao(Icone::Salvar, &t!("captura.acao_salvar"));
    let ler_texto = icone::botao(Icone::LerTexto, &t!("captura.acao_ler_texto"));
    let esconder = icone::botao(Icone::Esconder, &t!("captura.acao_esconder"));
    let perguntar = icone::botao(Icone::Ia, &t!("captura.acao_perguntar"));
    let traduzir = icone::botao(Icone::Traduzir, &t!("captura.acao_traduzir"));
    let fechar = icone::botao(Icone::Fechar, &t!("captura.acao_fechar"));
    fechar.add_css_class("perigo");

    let separador_da_ia = gtk::Separator::new(gtk::Orientation::Vertical);
    raiz.append(&copiar);
    raiz.append(&salvar);
    raiz.append(&separador_da_ia);
    raiz.append(&ler_texto);
    raiz.append(&esconder);
    raiz.append(&perguntar);
    raiz.append(&traduzir);
    raiz.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    raiz.append(&fechar);

    // O separador e os quatro botões de IA somem juntos quando as ações de IA estão desligadas.
    let grupo_da_ia: [&gtk::Widget; 5] = [
        separador_da_ia.upcast_ref(),
        ler_texto.upcast_ref(),
        esconder.upcast_ref(),
        perguntar.upcast_ref(),
        traduzir.upcast_ref(),
    ];
    for widget in grupo_da_ia {
        widget.set_visible(com_ia);
    }

    BarraAcoes {
        raiz,
        copiar,
        salvar,
        fechar,
        ler_texto,
        esconder,
        perguntar,
        traduzir,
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
