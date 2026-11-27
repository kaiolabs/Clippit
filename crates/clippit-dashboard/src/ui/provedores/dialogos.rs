//! Caixas de diálogo da página: consentimento da nuvem, confirmações e aviso de erro.

use crate::ui::conf;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::rc::Rc;

const CONSENTIMENTO_NUVEM: &str = "Ao ligar a nuvem, estas tarefas podem enviar texto ao provedor que você escolher:\n\n\
• Corretor: o texto que você digita em qualquer campo (depois da checagem do dicionário)\n\
• Chat: suas perguntas, o resultado das ferramentas (arquivos, área de transferência, comandos) e os prints que pedir\n\
• Assistente: a conversa na tela (texto lido por OCR e o print)\n\
• Ações no texto: o texto selecionado\n\
• Doutor: trechos dos logs do Clippit";

/// Pede consentimento antes de ligar a nuvem ou de gravar um modelo remoto com a nuvem desligada.
pub(super) fn consentir_nuvem(
    parent: Option<&gtk::Window>,
    on_ok: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
) {
    let dialog = adw::MessageDialog::new(
        parent,
        Some("Ligar provedores na nuvem?"),
        Some(CONSENTIMENTO_NUVEM),
    );
    dialog.add_response("cancelar", "Cancelar");
    dialog.add_response("ligar", "Ligar a nuvem");
    dialog.set_default_response(Some("cancelar"));
    dialog.connect_response(None, move |d, resp| {
        if resp == "ligar" {
            conf::set("nuvem", "true");
            on_ok();
        } else {
            on_cancel();
        }
        d.close();
    });
    dialog.present();
}

/// O que a caixa de confirmação pergunta.
pub(super) struct Pergunta<'a> {
    pub(super) titulo: &'a str,
    pub(super) texto: &'a str,
    /// Um comando que vai rodar: aparece em letra de máquina, e dá para selecionar e copiar.
    pub(super) comando: Option<&'a str>,
    pub(super) botao_ok: &'a str,
    /// O botão vermelho do app, para o que apaga algo.
    pub(super) perigoso: bool,
}

/// Pergunta antes de mudar o computador (instalar um programa) ou de apagar algo (uma chave, um provedor).
/// Nada acontece se a pessoa fechar a caixa ou escolher Cancelar.
pub(super) fn confirmar(
    widget: &impl IsA<gtk::Widget>,
    pergunta: &Pergunta,
    on_ok: impl Fn() + 'static,
) {
    let parent = widget.root().and_downcast::<gtk::Window>();
    let dialog =
        adw::MessageDialog::new(parent.as_ref(), Some(pergunta.titulo), Some(pergunta.texto));
    if let Some(comando) = pergunta.comando {
        let rotulo = gtk::Label::new(Some(comando));
        rotulo.add_css_class("monospace");
        rotulo.add_css_class("clip-comando");
        rotulo.set_selectable(true);
        rotulo.set_wrap(true);
        rotulo.set_xalign(0.0);
        dialog.set_extra_child(Some(&rotulo));
    }
    dialog.add_response("cancelar", "Cancelar");
    dialog.add_response("ok", pergunta.botao_ok);
    if pergunta.perigoso {
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    }
    dialog.set_default_response(Some("cancelar"));
    dialog.set_close_response("cancelar");
    dialog.connect_response(None, move |d, resp| {
        if resp == "ok" {
            on_ok();
        }
        d.close();
    });
    dialog.present();
}

/// Caixa com um botão só, para o erro que a pessoa precisa ler.
pub(super) fn avisar(widget: &impl IsA<gtk::Widget>, titulo: &str, texto: &str) {
    let parent = widget.root().and_downcast::<gtk::Window>();
    let dialog = adw::MessageDialog::new(parent.as_ref(), Some(titulo), Some(texto));
    dialog.add_response("ok", "OK");
    dialog.set_default_response(Some("ok"));
    dialog.connect_response(None, |d, _| d.close());
    dialog.present();
}
