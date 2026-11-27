//! Caixas de diálogo da página: consentimento da nuvem e aviso de erro.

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

/// Caixa com um botão só, para o erro que a pessoa precisa ler.
pub(super) fn avisar(widget: &impl IsA<gtk::Widget>, titulo: &str, texto: &str) {
    let parent = widget.root().and_downcast::<gtk::Window>();
    let dialog = adw::MessageDialog::new(parent.as_ref(), Some(titulo), Some(texto));
    dialog.add_response("ok", "OK");
    dialog.set_default_response(Some("ok"));
    dialog.connect_response(None, |d, _| d.close());
    dialog.present();
}
