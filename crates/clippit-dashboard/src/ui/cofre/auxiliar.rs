//! Funções auxiliares compartilhadas pela página Cofre.

use super::logic::{rotulo_origem, validar_senha_par};
use crate::ui::kit::dialogos;
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::RefCell;

/// Roda `trabalho` numa thread e entrega o resultado a `depois` na thread da interface.
pub fn em_fundo<R, F, D>(trabalho: F, depois: D)
where
    F: FnOnce() -> Result<R, String> + Send + 'static,
    R: Send + 'static,
    D: FnOnce(Result<R, String>) + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(trabalho());
    });
    let depois = RefCell::new(Some(depois));
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(t!("dash.cofre.operacao_cancelada").into_owned())
            }
        };
        if let Some(f) = depois.borrow_mut().take() {
            f(r);
        }
        gtk::glib::ControlFlow::Break
    });
}

pub fn texto_origem(origem: &str) -> String {
    match rotulo_origem(origem) {
        "manual" => t!("dash.cofre.origin_manual").to_string(),
        "historico" => t!("dash.cofre.origin_historico").to_string(),
        "fixado" => t!("dash.cofre.origin_fixado").to_string(),
        "importado" => t!("dash.cofre.origin_importado").to_string(),
        _ => t!("dash.cofre.origin_outro").to_string(),
    }
}

pub fn aviso(parent: Option<&gtk::Window>, titulo: &str, texto: &str) {
    if let Some(p) = parent {
        dialogos::informar(p, titulo, texto);
    } else {
        eprintln!("{titulo}: {texto}");
    }
}

pub fn confirmar(
    parent: Option<&gtk::Window>,
    titulo: &str,
    texto: &str,
    depois: impl FnOnce(bool) + 'static,
) {
    let Some(p) = parent else {
        depois(false);
        return;
    };
    dialogos::confirmar(
        p,
        titulo,
        texto,
        &t!("dash.cofre.confirm"),
        true,
        move || depois(true),
    );
}

pub fn validar_par_senhas(vals: &[String], err: &gtk::Label) -> bool {
    if let Err(code) = validar_senha_par(&vals[0], &vals[1]) {
        let msg = match code {
            "weak" => t!("dash.cofre.error_weak"),
            _ => t!("dash.cofre.error_mismatch"),
        };
        err.set_text(&msg);
        err.set_visible(true);
        return false;
    }
    err.set_visible(false);
    true
}

pub fn validar_troca_senha(vals: &[String], err: &gtk::Label) -> bool {
    if vals.len() < 3 {
        return false;
    }
    if let Err(code) = validar_senha_par(&vals[1], &vals[2]) {
        let msg = match code {
            "weak" => t!("dash.cofre.error_weak"),
            _ => t!("dash.cofre.error_mismatch"),
        };
        err.set_text(&msg);
        err.set_visible(true);
        return false;
    }
    err.set_visible(false);
    true
}
