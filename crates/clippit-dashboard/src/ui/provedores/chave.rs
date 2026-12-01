//! A chave de API de um provedor: mostrar a chave abreviada, colar uma nova, trocar e remover.

use super::apresentacao::{
    chave_removivel, dica_sem_chave, subtitulo_chave, texto, titulo_provedor,
};
use super::dialogos::{avisar, confirmar};
use super::widgets::{botao, botao_de_pagina, botao_perigo, linha};
use super::{msg_sem_resposta, AtualizarLista, Contexto};
use crate::ui::backend::{run_async, run_async_stdin};
use crate::ui::ia_ref::parse_json_resposta;
use crate::ui::kit::dialogos::perguntar as kit_perguntar;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;

pub(super) fn montar(exp: &adw::ExpanderRow, p: &Value, ctx: &Contexto) {
    let id = p["id"].as_str().unwrap_or("");
    let campo = campo_de_colar(id, ctx);
    if p["tem_chave"].as_bool() != Some(true) {
        let sem_chave = linha(&t!("dash.nuvem.chave_titulo"), &dica_sem_chave(ctx.keyring));
        if let Some(url) = texto(p, "chave_url") {
            sem_chave.add_suffix(&botao_de_pagina(&t!("dash.nuvem.chave_criar"), url));
        }
        exp.add_row(&sem_chave);
        exp.add_row(&campo);
        return;
    }

    let com_chave = linha(&t!("dash.nuvem.chave_titulo"), "");
    com_chave.set_use_markup(true);
    com_chave.set_subtitle(&subtitulo_chave(p));
    campo.set_visible(false);
    let trocar = botao(&t!("dash.nuvem.chave_trocar"));
    trocar.connect_clicked({
        let campo = campo.clone();
        move |_| {
            campo.set_visible(true);
            campo.grab_focus();
        }
    });
    com_chave.add_suffix(&trocar);
    if chave_removivel(p) {
        com_chave.add_suffix(&botao_remover(p, ctx));
    }
    exp.add_row(&com_chave);
    exp.add_row(&campo);
}

fn campo_de_colar(id: &str, ctx: &Contexto) -> adw::PasswordEntryRow {
    let campo = adw::PasswordEntryRow::new();
    campo.set_title(&t!("dash.nuvem.chave_colar"));
    campo.set_show_apply_button(true);
    let (id, ctx) = (id.to_string(), ctx.clone());
    campo.connect_apply(move |campo| {
        let chave = campo.text().trim().to_string();
        if chave.is_empty() {
            return;
        }
        ctx.memoria.esquecer_teste(&id);
        salvar_chave(campo, &id, &chave, false, ctx.atualizar.clone());
        campo.set_text("");
    });
    campo
}

fn botao_remover(p: &Value, ctx: &Contexto) -> gtk::Button {
    let remover = botao_perigo(&t!("dash.nuvem.chave_remover"));
    let (id, nome, ctx) = (
        p["id"].as_str().unwrap_or("").to_string(),
        titulo_provedor(p),
        ctx.clone(),
    );
    remover.connect_clicked(move |origem| {
        let titulo = t!("dash.nuvem.chave_remover_titulo", nome = nome);
        let (id, ctx) = (id.clone(), ctx.clone());
        confirmar(
            origem,
            &titulo,
            &t!("dash.nuvem.chave_remover_corpo"),
            &t!("dash.nuvem.chave_remover_confirmar"),
            true,
            move || {
                ctx.memoria.esquecer_teste(&id);
                let atualizar = ctx.atualizar.clone();
                run_async(&["--chave-apagar", &id], move |_| atualizar());
            },
        );
    });
    remover
}

pub(super) fn salvar_chave(
    widget: &impl IsA<gtk::Widget>,
    id: &str,
    chave: &str,
    arquivo: bool,
    refresh: AtualizarLista,
) {
    let mut args = vec!["--chave-salvar", id];
    let arquivo_flag;
    if arquivo {
        arquivo_flag = "--arquivo".to_string();
        args.push(&arquivo_flag);
    }
    let chave_owned = chave.to_string();
    run_async_stdin(&args, chave, {
        let widget = widget.clone();
        let id = id.to_string();
        let chave_owned = chave_owned.clone();
        move |out| {
            let v = parse_json_resposta(&out);
            if v["ok"].as_bool() == Some(true) {
                refresh();
                return;
            }
            if v["codigo"].as_str() == Some("sem_keyring") && !arquivo {
                let corpo = t!("dash.nuvem.chave_arquivo_corpo");
                kit_perguntar(
                    &widget,
                    &t!("dash.nuvem.chave_arquivo_titulo"),
                    &corpo,
                    &t!("dash.nuvem.chave_arquivo_confirmar"),
                    false,
                    {
                        let id2 = id.clone();
                        let chave2 = chave_owned.clone();
                        let refresh2 = refresh.clone();
                        let w2 = widget.clone();
                        move |aceitou| {
                            if aceitou {
                                salvar_chave(&w2, &id2, &chave2, true, refresh2.clone());
                            }
                        }
                    },
                );
                return;
            }
            let detalhe = v["erro"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(msg_sem_resposta);
            eprintln!("❌ --chave-salvar: {detalhe}");
            let humano = t!("dash.nuvem.servico_indisponivel");
            avisar(&widget, &t!("dash.nuvem.chave_erro_salvar_titulo"), &humano);
        }
    });
}
