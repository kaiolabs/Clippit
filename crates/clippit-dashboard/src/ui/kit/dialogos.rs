//! Caixas de confirmação no padrão `AdwAlertDialog`: quem apaga ou muda algo tem o botão de confirmar em
//! vermelho e o Enter cancela; quem só segue em frente tem o botão de confirmar em azul e o Enter confirma.
//! Nenhuma tela monta o seu próprio diálogo: ou usa uma destas funções ou fala com o kit.
//!
//! `confirmar*` só chama de volta se o usuário aceitar. `perguntar*` chama de volta SEMPRE, dizendo se aceitou
//! (`true`) ou cancelou/fechou (`false`): é o que a tela precisa quando tem algo a limpar nos dois casos, como os
//! campos de senha do cofre.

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
    perguntar(
        pai,
        titulo,
        corpo,
        rotulo_confirmar,
        destrutiva,
        move |aceitou| {
            if aceitou {
                ao_confirmar();
            }
        },
    );
}

/// Como `confirmar`, com um conteúdo entre o texto e os botões: campos de senha, um comando para copiar, uma
/// lista. O conteúdo pertence a quem chamou, que lê o que o usuário digitou dentro de `ao_confirmar`.
pub fn confirmar_com_conteudo(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    conteudo: &impl IsA<gtk::Widget>,
    rotulo_confirmar: &str,
    destrutiva: bool,
    ao_confirmar: impl FnOnce() + 'static,
) {
    perguntar_com_conteudo(
        pai,
        titulo,
        corpo,
        conteudo,
        rotulo_confirmar,
        destrutiva,
        move |aceitou| {
            if aceitou {
                ao_confirmar();
            }
        },
    );
}

/// Como `confirmar`, mas `ao_responder` roda sempre e recebe `true` se o usuário aceitou.
pub fn perguntar(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    rotulo_confirmar: &str,
    destrutiva: bool,
    ao_responder: impl FnOnce(bool) + 'static,
) {
    montar(
        pai,
        titulo,
        corpo,
        None::<&gtk::Widget>,
        rotulo_confirmar,
        destrutiva,
        ao_responder,
    );
}

/// Como `confirmar_com_conteudo`, mas `ao_responder` roda sempre e recebe `true` se o usuário aceitou. Aceitar,
/// cancelar, apertar Esc e fechar a janela passam por aqui: é o lugar de limpar o que o conteúdo guardou.
pub fn perguntar_com_conteudo(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    conteudo: &impl IsA<gtk::Widget>,
    rotulo_confirmar: &str,
    destrutiva: bool,
    ao_responder: impl FnOnce(bool) + 'static,
) {
    montar(
        pai,
        titulo,
        corpo,
        Some(conteudo),
        rotulo_confirmar,
        destrutiva,
        ao_responder,
    );
}

/// Aviso com um só botão ("Entendi"): para explicar algo que o usuário precisa ler antes de seguir.
pub fn informar(pai: &impl IsA<gtk::Widget>, titulo: &str, corpo: &str) {
    let dialogo = adw::AlertDialog::new(Some(titulo), Some(corpo));
    dialogo.add_response("ok", &t!("kit.entendi"));
    dialogo.set_default_response(Some("ok"));
    dialogo.set_close_response("ok");
    dialogo.present(Some(pai));
}

fn montar(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    corpo: &str,
    conteudo: Option<&impl IsA<gtk::Widget>>,
    rotulo_confirmar: &str,
    destrutiva: bool,
    ao_responder: impl FnOnce(bool) + 'static,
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
    // Quem apaga ou desfaz algo não pode ser confirmado sem querer: o Enter cancela.
    dialogo.set_default_response(Some(if destrutiva { "cancelar" } else { "confirmar" }));
    dialogo.set_close_response("cancelar");
    dialogo.set_extra_child(conteudo);
    dialogo.choose(pai, gtk::gio::Cancellable::NONE, move |resposta| {
        ao_responder(resposta == "confirmar");
    });
}
