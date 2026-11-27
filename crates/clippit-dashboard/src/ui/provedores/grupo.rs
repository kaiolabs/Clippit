//! Grupo de linhas que a página refaz a cada atualização.

use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

/// Grupo cujas linhas são refeitas a cada atualização. O `AdwPreferencesGroup` só tira os filhos que
/// ele mesmo recebeu em `add`: `first_child()` devolve o box interno dele, que não sai, e um laço
/// "tira o primeiro filho" nunca termina. Por isso as linhas ficam guardadas aqui.
#[derive(Clone)]
pub(super) struct GrupoDinamico {
    grupo: adw::PreferencesGroup,
    linhas: Rc<RefCell<Vec<gtk::Widget>>>,
}

impl GrupoDinamico {
    pub(super) fn novo(grupo: &adw::PreferencesGroup) -> Self {
        Self {
            grupo: grupo.clone(),
            linhas: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub(super) fn adicionar(&self, linha: &impl IsA<gtk::Widget>) {
        self.grupo.add(linha);
        self.linhas.borrow_mut().push(linha.clone().upcast());
    }

    pub(super) fn limpar(&self) {
        for linha in self.linhas.borrow_mut().drain(..) {
            self.grupo.remove(&linha);
        }
    }

    pub(super) fn vazio(&self) -> bool {
        self.linhas.borrow().is_empty()
    }
}
