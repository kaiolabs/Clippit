//! Cadastro de provedor compatível com OpenAI em janela modal.

use super::msg_sem_resposta;
use super::AtualizarLista;
use crate::ui::backend::run_async_stdin;
use crate::ui::ia_ref::parse_json_resposta;
use crate::ui::janela_de_cima;
use crate::ui::kit::linhas::{botao, Estilo};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::json;

pub(crate) fn botao_adicionar(refresh: AtualizarLista) -> gtk::Button {
    let b = botao(&t!("dash.nuvem.adicionar_provedor"), Estilo::Normal);
    b.connect_clicked({
        let refresh = refresh.clone();
        move |btn| abrir(btn, refresh.clone())
    });
    b
}

fn endereco_valido(url: &str) -> bool {
    let t = url.trim();
    t.starts_with("https://") || t.starts_with("http://")
}

/// Abre o formulário para o QA visual (sem rede ao confirmar).
#[cfg(test)]
pub(crate) fn abrir_qa(pai: &adw::Window, refresh: AtualizarLista) {
    abrir_dialogo(pai, refresh);
}

fn abrir(origem: &gtk::Button, refresh: AtualizarLista) {
    let Some(pai) = janela_de_cima(origem).and_then(|w| w.downcast::<adw::Window>().ok()) else {
        return;
    };
    abrir_dialogo(&pai, refresh);
}

fn abrir_dialogo(pai: &adw::Window, refresh: AtualizarLista) {
    let titulo_janela = t!("dash.nuvem.form_titulo");
    let win = adw::Window::builder()
        .title(&*titulo_janela)
        .modal(true)
        .transient_for(pai)
        .default_width(440)
        .default_height(400)
        .build();
    win.add_css_class("clippit-dashboard");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let cancelar = gtk::Button::with_label(&t!("dash.nuvem.form_cancelar"));
    cancelar.connect_clicked({
        let win = win.clone();
        move |_| win.close()
    });
    header.pack_start(&cancelar);
    let adicionar = gtk::Button::with_label(&t!("dash.nuvem.form_adicionar"));
    adicionar.add_css_class("suggested-action");
    header.pack_end(&adicionar);
    toolbar.add_top_bar(&header);

    let conteudo = gtk::Box::new(gtk::Orientation::Vertical, 0);
    conteudo.set_margin_top(12);
    conteudo.set_margin_bottom(12);
    conteudo.set_margin_start(12);
    conteudo.set_margin_end(12);

    let grupo = adw::PreferencesGroup::new();
    let nome = adw::EntryRow::new();
    nome.set_title(&t!("dash.nuvem.form_nome"));
    grupo.add(&nome);
    let url = adw::EntryRow::new();
    url.set_title(&t!("dash.nuvem.form_endereco"));
    url.set_text("");
    grupo.add(&url);
    let chave_sw = adw::SwitchRow::new();
    chave_sw.set_title(&t!("dash.nuvem.form_precisa_chave"));
    chave_sw.set_active(true);
    grupo.add(&chave_sw);

    let status = gtk::Label::new(None);
    status.set_wrap(true);
    status.set_xalign(0.0);
    status.add_css_class("error");

    conteudo.append(&grupo);
    conteudo.append(&status);

    toolbar.set_content(Some(&conteudo));
    win.set_content(Some(&toolbar));

    let adicionar_btn = adicionar.clone();
    adicionar.connect_clicked({
        let (nome, url, chave_sw, status, win, refresh, adicionar) = (
            nome.clone(),
            url.clone(),
            chave_sw.clone(),
            status.clone(),
            win.clone(),
            refresh,
            adicionar_btn.clone(),
        );
        move |_| {
            let endereco = url.text().to_string();
            if !endereco_valido(&endereco) {
                let msg = t!("dash.nuvem.form_erro_endereco");
                status.set_text(&msg);
                return;
            }
            status.set_text("");
            adicionar.set_sensitive(false);
            let msg = t!("dash.nuvem.form_adicionando");
            status.set_text(&msg);
            let body = json!({
                "nome": nome.text().to_string(),
                "base_url": endereco,
                "protocolo": "openai",
                "precisa_chave": chave_sw.is_active(),
            });
            let (status, win, refresh, adicionar) = (
                status.clone(),
                win.clone(),
                refresh.clone(),
                adicionar.clone(),
            );
            run_async_stdin(&["--provedor-adicionar"], &body.to_string(), move |out| {
                adicionar.set_sensitive(true);
                let v = parse_json_resposta(&out);
                if v["ok"].as_bool() == Some(true) {
                    win.close();
                    refresh();
                    return;
                }
                let detalhe = v["erro"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(msg_sem_resposta);
                eprintln!("❌ --provedor-adicionar: {detalhe}");
                let msg = t!("dash.nuvem.servico_indisponivel");
                status.set_text(&msg);
            });
        }
    });

    win.present();
}
