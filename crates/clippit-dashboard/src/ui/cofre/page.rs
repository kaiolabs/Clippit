//! Montagem da página Cofre.

use super::ativacao;
use super::contexto::ContextoUi;
use super::ipc::ClienteCofre;
use crate::ui::kit::ajustes;
use crate::ui::kit::estados;
use crate::ui::kit::linhas::{botao, grupo, grupo_com_acao, linha_info, linha_numero, Estilo};
use crate::ui::kit::selos;
use crate::ui::kit::Pagina;
use adw::prelude::*;
use clippit_core::Config;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

pub fn create_page() -> gtk::Widget {
    create_page_for(ClienteCofre::padrao())
}

fn montar_pagina(cliente: ClienteCofre) -> (gtk::Widget, Rc<ContextoUi>) {
    let banner_servico = estados::aviso_com_acao(
        &t!("dash.cofre.erro_servico"),
        &t!("dash.cofre.tentar_novamente"),
        || {},
    );
    banner_servico.set_revealed(false);

    let g_estado = grupo("", None);
    let linha_estado = adw::ActionRow::new();
    let selo_estado = selos::selo(&t!("dash.cofre.status_selo_sem"), selos::Tom::Neutro);
    let botao_principal = botao(&t!("dash.cofre.create_dots"), Estilo::Principal);
    linha_estado.add_suffix(&botao_principal);
    linha_estado.add_suffix(&selo_estado);
    linha_estado.set_activatable(false);
    g_estado.add(&linha_estado);
    let (linha_import_estado, btn_import_estado) = linha_com_botao(
        &t!("dash.cofre.import_estado_titulo"),
        &t!("dash.cofre.import_estado_desc"),
        &t!("dash.cofre.import"),
    );
    g_estado.add(&linha_import_estado);

    let btn_guardar = botao(&t!("dash.cofre.save_text_dots"), Estilo::Normal);
    let g_itens = grupo_com_acao(&t!("dash.cofre.group_items"), None, &btn_guardar);
    let lista_itens = gtk::ListBox::new();
    lista_itens.set_selection_mode(gtk::SelectionMode::None);
    lista_itens.add_css_class("boxed-list");
    g_itens.add(&lista_itens);

    let g_cand = grupo(
        &t!("dash.cofre.group_candidates"),
        Some(&t!("dash.cofre.candidates_desc_novo")),
    );
    let lista_cand = gtk::ListBox::new();
    lista_cand.set_selection_mode(gtk::SelectionMode::None);
    lista_cand.add_css_class("boxed-list");
    g_cand.add(&lista_cand);

    let g_senha = grupo(&t!("dash.cofre.grupo_senha"), None);
    let (linha_troca, btn_troca) = linha_com_botao(
        &t!("dash.cofre.trocar_linha_titulo"),
        &t!("dash.cofre.trocar_senha_desc"),
        &t!("dash.cofre.change_pass_dots"),
    );
    let (linha_exp, btn_exp) = linha_com_botao(
        &t!("dash.cofre.export_backup_titulo"),
        &t!("dash.cofre.export_backup_desc"),
        &t!("dash.cofre.export"),
    );
    g_senha.add(&linha_troca);
    g_senha.add(&linha_exp);

    let cfg = Config::load().unwrap_or_default();
    let g_opcoes = grupo(&t!("dash.cofre.grupo_opcoes"), None);
    let timer_status: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));

    let g_protege = grupo(&t!("dash.cofre.protege_grupo"), None);
    g_protege.add(&linha_info(
        &t!("dash.cofre.protege_linha"),
        &t!("dash.cofre.protege_linha_desc"),
    ));
    g_protege.add(&linha_info(
        &t!("dash.cofre.nao_protege_linha"),
        &t!("dash.cofre.nao_protege_linha_desc"),
    ));

    g_itens.set_visible(false);
    g_cand.set_visible(false);

    let grupos_conteudo: Vec<gtk::Widget> = vec![
        g_estado.clone().upcast(),
        g_itens.clone().upcast(),
        g_cand.clone().upcast(),
        g_senha.clone().upcast(),
        g_opcoes.clone().upcast(),
        g_protege.clone().upcast(),
    ];

    let ctx = ContextoUi::montar_campos(
        cliente,
        &banner_servico,
        &linha_estado,
        selo_estado,
        botao_principal.clone(),
        g_itens.clone(),
        lista_itens.clone(),
        g_cand.clone(),
        lista_cand.clone(),
        g_senha.clone(),
        linha_troca.clone(),
        linha_exp.clone(),
        linha_import_estado.clone(),
        grupos_conteudo,
        btn_guardar,
        btn_troca,
        btn_exp,
        btn_import_estado,
    );

    let ctx_timer = Rc::clone(&ctx);
    let timer_guard = timer_status.clone();
    g_opcoes.add(&linha_numero(
        &t!("dash.cofre.auto_lock"),
        &t!("dash.cofre.trava_subtitulo"),
        0.0,
        24.0 * 60.0,
        1.0,
        cfg.vault.auto_lock_minutes as f64,
        move |v| {
            ajustes::salvar_config(|c| c.vault.auto_lock_minutes = v as u32);
            if let Some(id) = timer_guard.borrow_mut().take() {
                id.remove();
            }
            let ctx = Rc::clone(&ctx_timer);
            let guardado = timer_status.clone();
            let id = gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(600),
                move || {
                    guardado.borrow_mut().take();
                    ctx.recarregar();
                },
            );
            *timer_status.borrow_mut() = Some(id);
        },
    ));
    g_opcoes.add(&ativacao::linha_lancador());

    let pagina = Pagina::nova()
        .com(&banner_servico)
        .com(&g_estado)
        .com(&g_itens)
        .com(&g_cand)
        .com(&g_senha)
        .com(&g_opcoes)
        .com(&g_protege);

    let ctx_refresh = Rc::clone(&ctx);
    let ctx_unmap = Rc::clone(&ctx);
    let widget = pagina.construir();
    widget.connect_map(move |_| ctx_refresh.recarregar());
    widget.connect_unmap(move |_| ctx_unmap.esconder_revelado());
    (widget, ctx)
}

pub fn create_page_for(cliente: ClienteCofre) -> gtk::Widget {
    montar_pagina(cliente).0
}

#[cfg(test)]
pub(crate) fn create_page_for_teste(cliente: ClienteCofre) -> (gtk::Widget, Rc<ContextoUi>) {
    montar_pagina(cliente)
}

fn linha_com_botao(titulo: &str, subtitulo: &str, rotulo: &str) -> (adw::ActionRow, gtk::Button) {
    let btn = botao(rotulo, Estilo::Normal);
    let linha = linha_info(titulo, subtitulo);
    linha.add_suffix(&btn);
    linha.set_activatable(false);
    (linha, btn)
}
