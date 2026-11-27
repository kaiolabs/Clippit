//! A chave de API de um provedor: mostrar a chave abreviada, colar uma nova, trocar e remover.
//! Ela fica no chaveiro do sistema ou, se não houver, em um arquivo restrito.

use super::apresentacao::{
    chave_removivel, dica_sem_chave, subtitulo_chave, texto, titulo_provedor,
};
use super::dialogos::{avisar, confirmar, Pergunta};
use super::widgets::{botao, botao_de_pagina, botao_perigo, linha};
use super::{AtualizarLista, Contexto, SEM_RESPOSTA};
use crate::ui::backend::{run_async, run_async_stdin};
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;

/// As linhas da chave no corpo do provedor. Sem chave: a dica, o botão para criar uma e o campo para colar.
/// Com chave: a chave abreviada (para reconhecer qual é, sem mostrá-la), Trocar e Remover.
pub(super) fn montar(exp: &adw::ExpanderRow, p: &Value, ctx: &Contexto) {
    let id = p["id"].as_str().unwrap_or("");
    let campo = campo_de_colar(id, ctx);
    if p["tem_chave"].as_bool() != Some(true) {
        let sem_chave = linha("Chave de API", dica_sem_chave(ctx.keyring));
        if let Some(url) = texto(p, "chave_url") {
            sem_chave.add_suffix(&botao_de_pagina("Criar chave", url));
        }
        exp.add_row(&sem_chave);
        exp.add_row(&campo);
        return;
    }

    let com_chave = linha("Chave de API", "");
    // A chave abreviada vai em letra de máquina (<tt>): o texto já vem escapado de `subtitulo_chave`.
    com_chave.set_use_markup(true);
    com_chave.set_subtitle(&subtitulo_chave(p));
    campo.set_visible(false);
    let trocar = botao("Trocar");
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

/// O campo onde se cola a chave: o botão do próprio campo guarda.
fn campo_de_colar(id: &str, ctx: &Contexto) -> adw::PasswordEntryRow {
    let campo = adw::PasswordEntryRow::new();
    campo.set_title("Cole a chave aqui");
    campo.set_show_apply_button(true);
    let (id, ctx) = (id.to_string(), ctx.clone());
    campo.connect_apply(move |campo| {
        let chave = campo.text().trim().to_string();
        if chave.is_empty() {
            return;
        }
        ctx.memoria.esquecer_teste(&id); // o teste antigo era de outra chave
        salvar_chave(campo, &id, &chave, false, ctx.atualizar.clone());
        campo.set_text("");
    });
    campo
}

/// "Remover…": pergunta antes e apaga o que o Clippit guardou.
fn botao_remover(p: &Value, ctx: &Contexto) -> gtk::Button {
    let remover = botao_perigo("Remover…");
    let (id, nome, ctx) = (
        p["id"].as_str().unwrap_or("").to_string(),
        titulo_provedor(p),
        ctx.clone(),
    );
    remover.connect_clicked(move |origem| {
        let titulo = format!("Remover a chave de {nome}?");
        let pergunta = Pergunta {
            titulo: &titulo,
            texto: "O Clippit apaga a chave que guardou. Você pode colar outra depois.",
            comando: None,
            botao_ok: "Remover",
            perigoso: true,
        };
        let (id, ctx) = (id.clone(), ctx.clone());
        confirmar(origem, &pergunta, move || {
            ctx.memoria.esquecer_teste(&id);
            let atualizar = ctx.atualizar.clone();
            run_async(&["--chave-apagar", &id], move |_| atualizar());
        });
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
                let parent = widget.root().and_downcast::<gtk::Window>();
                let dialog = adw::MessageDialog::new(
                    parent.as_ref(),
                    Some("Guardar chave em arquivo?"),
                    Some(
                        "O chaveiro do sistema não está disponível. Posso guardar em um arquivo só seu, com permissão restrita.",
                    ),
                );
                dialog.add_response("nao", "Cancelar");
                dialog.add_response("sim", "Guardar em arquivo");
                let id2 = id.clone();
                let chave2 = chave_owned.clone();
                let refresh2 = refresh.clone();
                let w2 = widget.clone();
                dialog.connect_response(None, move |d, resp| {
                    if resp == "sim" {
                        salvar_chave(&w2, &id2, &chave2, true, refresh2.clone());
                    }
                    d.close();
                });
                dialog.present();
                return;
            }
            avisar(
                &widget,
                "Não consegui guardar a chave",
                v["erro"].as_str().unwrap_or(SEM_RESPOSTA),
            );
        }
    });
}
