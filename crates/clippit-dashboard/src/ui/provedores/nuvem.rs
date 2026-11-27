//! Grupo "Nuvem": interruptor com consentimento, limite diário, reserva local e uso de hoje.

use super::dialogos::consentir_nuvem;
use crate::ui::conf;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) struct GrupoNuvem {
    pub(super) grupo: adw::PreferencesGroup,
    /// Linha "Uso de hoje": a página a preenche quando a lista de provedores chega.
    pub(super) uso: adw::ActionRow,
}

pub(super) fn construir() -> GrupoNuvem {
    let nuvem_g = adw::PreferencesGroup::new();
    nuvem_g.set_title("Nuvem");
    nuvem_g.set_description(Some(
        "Desligado, nada sai do seu computador. Ligado, só as tarefas que você ligar a um provedor enviam texto para ele.",
    ));

    let nuvem_sw_row = adw::ActionRow::new();
    nuvem_sw_row.set_title("Permitir provedores na nuvem");
    nuvem_sw_row.set_subtitle(
        "Vale para chaves de API e para as assinaturas pelo Claude Code e pelo Codex",
    );
    let nuvem_sw = gtk::Switch::new();
    nuvem_sw.set_active(conf::get_bool("nuvem", false));
    nuvem_sw.set_valign(gtk::Align::Center);
    nuvem_sw_row.add_suffix(&nuvem_sw);
    nuvem_sw_row.set_activatable_widget(Some(&nuvem_sw));
    nuvem_g.add(&nuvem_sw_row);

    let limite_row = adw::ActionRow::new();
    limite_row.set_title("Limite diário de pedidos");
    limite_row.set_subtitle("0 = sem limite");
    let limite = gtk::SpinButton::with_range(0., 10000., 50.);
    limite.set_value(
        conf::get("nuvem_limite_dia")
            .and_then(|s| s.parse().ok())
            .unwrap_or(500) as f64,
    );
    limite.set_valign(gtk::Align::Center);
    limite_row.add_suffix(&limite);
    limite_row.set_activatable_widget(Some(&limite));
    nuvem_g.add(&limite_row);

    let fallback_row = adw::ActionRow::new();
    fallback_row.set_title("Usar o modelo local se a nuvem falhar");
    let fallback_sw = gtk::Switch::new();
    fallback_sw.set_active(conf::get_bool("nuvem_fallback_local", true));
    fallback_sw.set_valign(gtk::Align::Center);
    fallback_row.add_suffix(&fallback_sw);
    fallback_row.set_activatable_widget(Some(&fallback_sw));
    nuvem_g.add(&fallback_row);

    let or_row = adw::ActionRow::new();
    or_row.set_title("OpenRouter: só provedores que não guardam meus dados");
    or_row.set_subtitle("Alguns modelos gratuitos podem sumir quando isso está ligado");
    let or_sw = gtk::Switch::new();
    or_sw.set_active(conf::get_bool("openrouter_negar_coleta", false));
    or_sw.set_valign(gtk::Align::Center);
    or_row.add_suffix(&or_sw);
    or_row.set_activatable_widget(Some(&or_sw));
    nuvem_g.add(&or_row);

    let uso_row = adw::ActionRow::new();
    uso_row.set_title("Uso de hoje");
    uso_row.set_subtitle("Carregando…");
    nuvem_g.add(&uso_row);

    let bloqueando = Rc::new(RefCell::new(false));
    {
        let sw = nuvem_sw.clone();
        let bloqueando = bloqueando.clone();
        nuvem_sw.connect_active_notify(move |s| {
            if *bloqueando.borrow() {
                return;
            }
            if s.is_active() {
                *bloqueando.borrow_mut() = true;
                s.set_active(false);
                *bloqueando.borrow_mut() = false;
                let sw2 = sw.clone();
                let parent = sw.root().and_downcast::<gtk::Window>();
                let bloqueando_ok = bloqueando.clone();
                let bloqueando_off = bloqueando.clone();
                let sw_cancel = sw.clone();
                consentir_nuvem(
                    parent.as_ref(),
                    Rc::new(move || {
                        *bloqueando_ok.borrow_mut() = true;
                        sw2.set_active(true);
                        *bloqueando_ok.borrow_mut() = false;
                    }),
                    Rc::new(move || {
                        *bloqueando_off.borrow_mut() = true;
                        sw_cancel.set_active(false);
                        *bloqueando_off.borrow_mut() = false;
                    }),
                );
            } else {
                conf::set("nuvem", "false");
            }
        });
    }
    limite.connect_value_changed(move |sp| {
        conf::set("nuvem_limite_dia", &format!("{}", sp.value() as i64));
    });
    fallback_sw.connect_active_notify(move |s| {
        conf::set(
            "nuvem_fallback_local",
            if s.is_active() { "true" } else { "false" },
        );
    });
    or_sw.connect_active_notify(move |s| {
        conf::set(
            "openrouter_negar_coleta",
            if s.is_active() { "true" } else { "false" },
        );
    });

    GrupoNuvem {
        grupo: nuvem_g,
        uso: uso_row,
    }
}
