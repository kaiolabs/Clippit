//! Formulário "Adicionar provedor compatível com OpenAI".

use super::{AtualizarLista, SEM_RESPOSTA};
use crate::ui::backend::run_async_stdin;
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::json;

/// `refresh` refaz a lista de provedores depois de um cadastro que deu certo.
pub(super) fn construir(refresh: AtualizarLista) -> adw::PreferencesGroup {
    let add_g = adw::PreferencesGroup::new();
    add_g.set_title("Adicionar provedor compatível com OpenAI");
    let nome_row = adw::EntryRow::new();
    nome_row.set_title("Nome");
    let url_row = adw::EntryRow::new();
    url_row.set_title("Endereço (https://… ou http://localhost…)");
    let chave_sw_row = adw::ActionRow::new();
    chave_sw_row.set_title("Precisa de chave");
    let chave_sw = gtk::Switch::new();
    chave_sw.set_active(true);
    chave_sw.set_valign(gtk::Align::Center);
    chave_sw_row.add_suffix(&chave_sw);
    chave_sw_row.set_activatable_widget(Some(&chave_sw));
    let add_btn_row = adw::ActionRow::new();
    add_btn_row.set_title("Cadastrar provedor");
    let add_btn = gtk::Button::with_label("Adicionar");
    add_btn.add_css_class("suggested-action");
    add_btn.set_valign(gtk::Align::Center);
    add_btn_row.add_suffix(&add_btn);
    add_g.add(&nome_row);
    add_g.add(&url_row);
    add_g.add(&chave_sw_row);
    add_g.add(&add_btn_row);

    add_btn.connect_clicked({
        let (nome_row, url_row, chave_sw, add_btn_row, refresh_add) = (
            nome_row.clone(),
            url_row.clone(),
            chave_sw.clone(),
            add_btn_row.clone(),
            refresh,
        );
        move |_| {
            let body = json!({
                "nome": nome_row.text().to_string(),
                "base_url": url_row.text().to_string(),
                "protocolo": "openai",
                "precisa_chave": chave_sw.is_active(),
            });
            add_btn_row.set_subtitle("Adicionando…");
            let (nome_row, url_row, add_btn_row, refresh_add) = (
                nome_row.clone(),
                url_row.clone(),
                add_btn_row.clone(),
                refresh_add.clone(),
            );
            run_async_stdin(&["--provedor-adicionar"], &body.to_string(), move |out| {
                let v = parse_json_resposta(&out);
                if v["ok"].as_bool() == Some(true) {
                    add_btn_row.set_subtitle("");
                    nome_row.set_text("");
                    url_row.set_text("");
                    refresh_add();
                } else {
                    add_btn_row.set_subtitle(v["erro"].as_str().unwrap_or(SEM_RESPOSTA));
                }
            });
        }
    });

    add_g
}
