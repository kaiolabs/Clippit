//! Grupos de linhas que a página refaz a cada atualização.

use super::apresentacao::Grupo;
use crate::ui::kit::linhas::grupo as pref_grupo;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

/// Grupo cujas linhas são refeitas a cada atualização.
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

fn grupo_com_desc(grupo: Grupo) -> adw::PreferencesGroup {
    match grupo {
        Grupo::Assinaturas => pref_grupo(
            &t!("dash.nuvem.grupo_assinaturas_titulo"),
            Some(&t!("dash.nuvem.grupo_assinaturas_desc")),
        ),
        Grupo::ChavesDeApi => pref_grupo(
            &t!("dash.nuvem.grupo_chaves_titulo"),
            Some(&t!("dash.nuvem.grupo_chaves_desc")),
        ),
        Grupo::NoComputador => pref_grupo(
            &t!("dash.nuvem.grupo_locais_titulo"),
            Some(&t!("dash.nuvem.grupo_locais_desc")),
        ),
    }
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
            assinaturas: GrupoDinamico::novo(&grupo_com_desc(Grupo::Assinaturas)),
            chaves: GrupoDinamico::novo(&grupo_com_desc(Grupo::ChavesDeApi)),
            locais: GrupoDinamico::novo(&grupo_com_desc(Grupo::NoComputador)),
        }
    }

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

    #[allow(dead_code)]
    pub(super) fn vazio(&self) -> bool {
        self.assinaturas.vazio() && self.chaves.vazio() && self.locais.vazio()
    }

    pub(super) fn mostrar_os_que_tem_linhas(&self) {
        for g in [&self.assinaturas, &self.chaves, &self.locais] {
            g.grupo.set_visible(!g.vazio());
        }
    }

    pub(super) fn botao_chaves_cabecalho(&self) -> &adw::PreferencesGroup {
        &self.chaves.grupo
    }
}
