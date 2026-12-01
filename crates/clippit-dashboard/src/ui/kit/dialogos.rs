//! Caixas de confirmação no padrão `AdwAlertDialog`: o botão de cancelar é sempre o padrão e a ação que
//! apaga ou muda algo fica em vermelho.

use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

/// Pergunta antes de fazer algo e só chama `ao_confirmar` se o usuário aceitar.
/// `destrutiva` pinta o botão de confirmar de vermelho (apagar, remover, desconectar).
pub fn confirmar(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    rotulo_confirmar: &str,
    destrutiva: bool,
    ao_confirmar: impl FnOnce() + 'static,
) {
    let dialogo = adw::AlertDialog::new(Some(titulo), Some(corpo));
    dialogo.add_response("cancelar", &t!("kit.cancelar"));
    dialogo.add_response("confirmar", rotulo_confirmar);
    dialogo.set_response_appearance(
        "confirmar",
        if destrutiva {
            adw::ResponseAppearance::Destructive
        } else {
            adw::ResponseAppearance::Suggested
        },
    );
    dialogo.set_default_response(Some("cancelar"));
    dialogo.set_close_response("cancelar");
    dialogo.choose(pai, gtk::gio::Cancellable::NONE, move |resposta| {
        if resposta == "confirmar" {
            ao_confirmar();
        }
    });
}

/// Aviso com um só botão ("Entendi"): para explicar algo que o usuário precisa ler antes de seguir.
pub fn informar(pai: &impl IsA<gtk::Widget>, titulo: &str, corpo: &str) {
    let dialogo = adw::AlertDialog::new(Some(titulo), Some(corpo));
    dialogo.add_response("ok", &t!("kit.entendi"));
    dialogo.set_default_response(Some("ok"));
    dialogo.set_close_response("ok");
    dialogo.present(Some(pai));
}
