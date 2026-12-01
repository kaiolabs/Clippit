//! Avisos curtos no pé da janela ("Salvo", "Não consegui salvar…"), no padrão `AdwToast`.
//!
//! O painel instala uma única sobreposição na janela principal; qualquer página chama `mostrar`/`erro` sem
//! precisar saber onde ela está.

use adw::prelude::*;
use gtk::glib;
use libadwaita as adw;
use std::cell::RefCell;

thread_local! {
    static SOBREPOSICAO: RefCell<Option<glib::WeakRef<adw::ToastOverlay>>> = const { RefCell::new(None) };
}

pub(crate) fn instalar(sobreposicao: &adw::ToastOverlay) {
    SOBREPOSICAO.with(|s| *s.borrow_mut() = Some(sobreposicao.downgrade()));
}

/// Confirmação rápida de algo que deu certo.
pub fn mostrar(texto: &str) {
    enviar(adw::Toast::new(texto));
}

/// Algo que falhou e o usuário precisa saber: fica mais tempo e passa na frente dos outros avisos.
pub fn erro(texto: &str) {
    let aviso = adw::Toast::new(texto);
    aviso.set_timeout(6);
    aviso.set_priority(adw::ToastPriority::High);
    enviar(aviso);
}

fn enviar(aviso: adw::Toast) {
    let sobreposicao = SOBREPOSICAO.with(|s| s.borrow().as_ref().and_then(|w| w.upgrade()));
    match sobreposicao {
        Some(s) => s.add_toast(aviso),
        None => eprintln!("ℹ️  {}", aviso.title().unwrap_or_default()),
    }
}
