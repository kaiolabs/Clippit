//! Grupos de linhas que a página refaz a cada atualização.

use super::apresentacao::Grupo;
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

fn grupo_com(titulo: &str, descricao: &str) -> adw::PreferencesGroup {
    let grupo = adw::PreferencesGroup::new();
    grupo.set_title(titulo);
    grupo.set_description(Some(descricao));
    grupo
}

/// Os três grupos de provedores da página, na ordem em que aparecem.
#[derive(Clone)]
pub(super) struct Grupos {
    assinaturas: GrupoDinamico,
    chaves: GrupoDinamico,
    locais: GrupoDinamico,
}

impl Grupos {
    pub(super) fn novo() -> Self {
        Self {
            assinaturas: GrupoDinamico::novo(&grupo_com(
                "Assinaturas",
                "Use o Claude ou o ChatGPT que você já paga, sem chave de API. O texto das tarefas que você ligar a eles sai do seu computador.",
            )),
            chaves: GrupoDinamico::novo(&grupo_com(
                "Chaves de API",
                "Serviços na internet: o texto das tarefas que você ligar a eles sai do seu computador. A chave fica guardada neste computador e aparece só abreviada.",
            )),
            locais: GrupoDinamico::novo(&grupo_com(
                "No seu computador",
                "Rodam aqui ou na rede da sua casa: nada vai para a internet.",
            )),
        }
    }

    /// Os grupos, para pôr na página na ordem certa.
    pub(super) fn para_a_pagina(&self) -> [&adw::PreferencesGroup; 3] {
        [
            &self.assinaturas.grupo,
            &self.chaves.grupo,
            &self.locais.grupo,
        ]
    }

    pub(super) fn do_grupo(&self, grupo: Grupo) -> &GrupoDinamico {
        match grupo {
            Grupo::Assinaturas => &self.assinaturas,
            Grupo::ChavesDeApi => &self.chaves,
            Grupo::NoComputador => &self.locais,
        }
    }

    pub(super) fn limpar(&self) {
        self.assinaturas.limpar();
        self.chaves.limpar();
        self.locais.limpar();
    }

    pub(super) fn vazio(&self) -> bool {
        self.assinaturas.vazio() && self.chaves.vazio() && self.locais.vazio()
    }

    /// Um grupo sem linhas some, para não deixar um título solto.
    pub(super) fn mostrar_os_que_tem_linhas(&self) {
        for g in [&self.assinaturas, &self.chaves, &self.locais] {
            g.grupo.set_visible(!g.vazio());
        }
    }
}
