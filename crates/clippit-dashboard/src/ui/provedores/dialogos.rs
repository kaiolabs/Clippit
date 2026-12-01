//! Caixas de diálogo da página: consentimento da nuvem e confirmações (delegam ao kit).

use crate::ui::kit::ajustes;
use crate::ui::kit::dialogos::{
    confirmar as kit_confirmar, confirmar_com_conteudo, informar, perguntar,
};
use gtk::prelude::*;
use rust_i18n::t;
use std::rc::Rc;

/// Pede consentimento antes de ligar a nuvem (assinatura usada pelo seletor de modelos e pelo interruptor da página).
pub(super) fn consentir_nuvem(
    parent: Option<&gtk::Window>,
    on_ok: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
) {
    let Some(janela) = parent else {
        on_cancel();
        return;
    };
    let corpo = t!("dash.nuvem.consentir_corpo");
    perguntar(
        janela,
        &t!("dash.nuvem.consentir_titulo"),
        &corpo,
        &t!("dash.nuvem.consentir_ligar"),
        true,
        move |aceitou| {
            if aceitou {
                ajustes::salvar_conf("nuvem", "true");
                on_ok();
            } else {
                on_cancel();
            }
        },
    );
}

pub(super) fn confirmar(
    widget: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    rotulo_confirmar: &str,
    destrutiva: bool,
    on_ok: impl FnOnce() + 'static,
) {
    kit_confirmar(widget, titulo, corpo, rotulo_confirmar, destrutiva, on_ok);
}

/// Pergunta antes de mudar o computador ou apagar algo, com comando opcional copiável.
pub(super) fn confirmar_comando(
    widget: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    comando: Option<&str>,
    rotulo_confirmar: &str,
    destrutiva: bool,
    on_ok: impl FnOnce() + 'static,
) {
    if let Some(comando) = comando {
        let rotulo = gtk::Label::new(Some(comando));
        rotulo.add_css_class("monospace");
        rotulo.add_css_class("clip-comando");
        rotulo.set_selectable(true);
        rotulo.set_wrap(true);
        rotulo.set_xalign(0.0);
        confirmar_com_conteudo(
            widget,
            titulo,
            corpo,
            &rotulo,
            rotulo_confirmar,
            destrutiva,
            on_ok,
        );
    } else {
        confirmar(widget, titulo, corpo, rotulo_confirmar, destrutiva, on_ok);
    }
}

/// Caixa com um botão só, para o erro que a pessoa precisa ler.
pub(super) fn avisar(widget: &impl IsA<gtk::Widget>, titulo: &str, texto: &str) {
    informar(widget, titulo, texto);
}
