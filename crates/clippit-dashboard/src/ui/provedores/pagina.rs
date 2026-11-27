//! Monta a página "Provedores de IA" e refaz a lista de provedores quando algo muda.

use super::formulario;
use super::grupo::GrupoDinamico;
use super::lista::preencher_provedores;
use super::nuvem;
use super::{AtualizarLista, SlotAtualizar, SEM_RESPOSTA};
use crate::ui::backend::run_async;
use crate::ui::ia_ref::{format_uso_hoje, parse_json_resposta};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    let dados: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(None));
    let grupo_provedores = adw::PreferencesGroup::new();
    grupo_provedores.set_title("Provedores");
    let provedores_g = GrupoDinamico::novo(&grupo_provedores);
    let linha_carga = adw::ActionRow::new();
    linha_carga.set_title("Carregando…");
    provedores_g.adicionar(&linha_carga);

    let nuvem = nuvem::construir();
    let uso_row = nuvem.uso.clone();
    page.add(&nuvem.grupo);
    page.add(&grupo_provedores);

    let refresh_slot: SlotAtualizar = Rc::new(RefCell::new(None));
    let refresh: AtualizarLista = {
        let (dados, grupo, uso_row, refresh_slot) = (
            dados.clone(),
            provedores_g.clone(),
            uso_row.clone(),
            refresh_slot.clone(),
        );
        Rc::new(move || {
            run_async(&["--provedores"], {
                let (dados, grupo, uso_row, refresh_slot) = (
                    dados.clone(),
                    grupo.clone(),
                    uso_row.clone(),
                    refresh_slot.clone(),
                );
                move |out| {
                    let v = parse_json_resposta(&out);
                    *dados.borrow_mut() = if v.is_null() { None } else { Some(v.clone()) };
                    if let Some(ref d) = *dados.borrow() {
                        uso_row.set_subtitle(&format_uso_hoje(&d["uso_hoje"]));
                    } else {
                        uso_row.set_subtitle("Não consegui carregar o uso");
                    }
                    grupo.limpar();
                    if let Some(d) = dados.borrow().as_ref() {
                        if let Some(r) = refresh_slot.borrow().clone() {
                            preencher_provedores(&grupo, d, r);
                        }
                    }
                    if grupo.vazio() {
                        let err = adw::ActionRow::new();
                        err.set_title("Serviço indisponível");
                        err.set_subtitle(SEM_RESPOSTA);
                        grupo.adicionar(&err);
                    }
                }
            });
        })
    };
    *refresh_slot.borrow_mut() = Some(refresh.clone());

    page.add(&formulario::construir(refresh.clone()));

    // Primeira carga da lista.
    refresh();

    page.upcast()
}
