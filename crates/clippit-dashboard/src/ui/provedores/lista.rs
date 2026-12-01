//! A linha de cada provedor: o cabeçalho (nome, selos, botão) e o corpo, que depende do tipo.

use super::apresentacao::{
    e_assinatura, grupo_do_provedor, selos, subtitulo_provedor, titulo_provedor, Grupo,
};
use super::grupo::Grupos;
use super::widgets::{linha_aviso, selo};
use super::{api, assinatura, Contexto};
use crate::ui::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;

/// Refaz todas as linhas com a resposta de `--provedores`: cada provedor no seu grupo.
pub(super) fn preencher(grupos: &Grupos, dados: &Value, ctx: &Contexto) {
    // As linhas antigas já saíram da tela: as peças e os desenhos delas também.
    ctx.memoria.nova_geracao();
    // O que deu certo já está na resposta nova; o que falhou fica para a linha explicar.
    ctx.memoria.limpar_concluidas();
    for aviso in dados["avisos"].as_array().into_iter().flatten() {
        if let Some(texto) = aviso.as_str() {
            grupos
                .do_grupo(Grupo::ChavesDeApi)
                .adicionar(&linha_aviso(texto));
        }
    }
    for p in dados["provedores"].as_array().into_iter().flatten() {
        grupos
            .do_grupo(grupo_do_provedor(p))
            .adicionar(&provedor(p, ctx));
    }
}

/// Uma linha que abre. No cabeçalho: nome, descrição, selos de estado e, nas assinaturas, o botão do próximo
/// passo. Dentro: o que cabe a cada tipo de provedor.
fn provedor(p: &Value, ctx: &Contexto) -> adw::ExpanderRow {
    let id = p["id"].as_str().unwrap_or("").to_string();
    let exp = adw::ExpanderRow::new();
    // O nome pode ser de um provedor que a pessoa cadastrou: um `&` ou `<` nele não pode apagar o título.
    exp.set_use_markup(false);
    exp.set_title(&titulo_provedor(p));
    exp.set_subtitle(&subtitulo_provedor(p));

    let cabecalho = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    cabecalho.set_valign(gtk::Align::Center);
    for (texto, tom) in selos(p) {
        cabecalho.append(&selo(&texto, tom));
    }
    if e_assinatura(p) {
        assinatura::montar(&exp, &cabecalho, p, ctx);
    } else {
        api::montar(&exp, p, ctx);
    }
    cabecalho.append(&style::seta_expansor(&exp));
    exp.add_suffix(&cabecalho);

    // As linhas que a pessoa abriu continuam abertas depois da atualização.
    exp.set_expanded(ctx.memoria.aberto(&id));
    let memoria = ctx.memoria.clone();
    exp.connect_expanded_notify(move |linha| memoria.lembrar_aberto(&id, linha.is_expanded()));
    exp
}
