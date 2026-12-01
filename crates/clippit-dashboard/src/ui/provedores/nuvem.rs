//! Grupo "Nuvem": interruptor com consentimento, limite diário, reserva local e uso de hoje.

use super::dialogos::consentir_nuvem;
use crate::ui::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{grupo, linha_liga_conf, linha_numero};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) struct GrupoNuvem {
    pub(super) grupo: adw::PreferencesGroup,
    pub(super) uso: adw::ActionRow,
}

pub(super) fn construir(ao_nuvem_ligada: Rc<dyn Fn(bool)>) -> GrupoNuvem {
    let nuvem_g = grupo(
        &t!("dash.nuvem.grupo_titulo"),
        Some(&t!("dash.nuvem.grupo_desc")),
    );

    let nuvem_ligada = conf::get_bool("nuvem", false);
    let sw = adw::SwitchRow::new();
    sw.set_title(&t!("dash.nuvem.ligar_titulo"));
    sw.set_subtitle(&t!("dash.nuvem.ligar_desc"));
    sw.set_active(nuvem_ligada);
    nuvem_g.add(&sw);

    let limite_valor = conf::get("nuvem_limite_dia")
        .and_then(|s| s.parse().ok())
        .unwrap_or(500) as f64;
    nuvem_g.add(&linha_numero(
        &t!("dash.nuvem.limite_titulo"),
        &t!("dash.nuvem.limite_desc"),
        0.,
        10000.,
        50.,
        limite_valor,
        |v| ajustes::salvar_conf("nuvem_limite_dia", &format!("{}", v as i64)),
    ));

    nuvem_g.add(&linha_liga_conf(
        &t!("dash.nuvem.fallback_titulo"),
        &t!("dash.nuvem.fallback_desc"),
        "nuvem_fallback_local",
        true,
    ));

    let uso_row = adw::ActionRow::new();
    uso_row.set_title(&t!("dash.nuvem.uso_titulo"));
    uso_row.set_subtitle(&t!("dash.nuvem.uso_carregando"));
    nuvem_g.add(&uso_row);

    let bloqueando = Rc::new(RefCell::new(false));
    {
        let bloqueando = bloqueando.clone();
        let sw2 = sw.clone();
        let ao_nuvem = ao_nuvem_ligada.clone();
        sw.connect_active_notify(move |s| {
            if *bloqueando.borrow() {
                return;
            }
            if s.is_active() {
                *bloqueando.borrow_mut() = true;
                s.set_active(false);
                *bloqueando.borrow_mut() = false;
                let sw_ok = sw2.clone();
                let sw_cancel = sw2.clone();
                let parent = sw2.root().and_downcast::<gtk::Window>();
                let bloqueando_ok = bloqueando.clone();
                let bloqueando_off = bloqueando.clone();
                let ao_nuvem_on = ao_nuvem.clone();
                let ao_nuvem_off = ao_nuvem.clone();
                consentir_nuvem(
                    parent.as_ref(),
                    Rc::new(move || {
                        *bloqueando_ok.borrow_mut() = true;
                        sw_ok.set_active(true);
                        *bloqueando_ok.borrow_mut() = false;
                        ao_nuvem_on(true);
                    }),
                    Rc::new(move || {
                        *bloqueando_off.borrow_mut() = true;
                        sw_cancel.set_active(false);
                        *bloqueando_off.borrow_mut() = false;
                        ao_nuvem_off(false);
                    }),
                );
            } else {
                ajustes::salvar_conf("nuvem", "false");
                ao_nuvem(false);
            }
        });
    }

    GrupoNuvem {
        grupo: nuvem_g,
        uso: uso_row,
    }
}
