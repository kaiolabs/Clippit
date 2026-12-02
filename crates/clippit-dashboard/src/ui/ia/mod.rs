//! Inteligência artificial: o ponto de partida. Liga e desliga a IA e cada função, e leva a cada lugar onde
//! ela é configurada (modelos locais, nuvem, assistente, documentos, agentes externos).

mod funcoes;
mod modelo_funcao;

use super::conf;
use super::kit::linhas::{grupo, linha_link, linha_link_resumo};
use super::kit::{Destino, Pagina};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

pub fn create_page() -> gtk::Widget {
    pagina(funcoes::grupos())
}

/// A página com o contexto dos modelos já em mãos (a tela de QA o entrega com dados de mentira).
#[cfg(test)]
fn pagina_com(ctx: std::rc::Rc<modelo_funcao::Contexto>) -> gtk::Widget {
    pagina(funcoes::grupos_com(ctx))
}

pub(crate) use modelo_funcao::{usos_de_provedor_agora, UsoDeProvedor};

#[cfg(test)]
pub(crate) use modelo_funcao::qa::desenhar as desenhar_qa;

fn pagina((estado, funcoes): (adw::PreferencesGroup, adw::PreferencesGroup)) -> gtk::Widget {
    Pagina::nova()
        .com(&estado)
        .com(&funcoes)
        .com(&onde_roda())
        .com(&conhecimento())
        .construir()
}

fn onde_roda() -> adw::PreferencesGroup {
    let g = grupo(&t!("dash.ia.onde_titulo"), Some(&t!("dash.ia.onde_desc")));
    g.add(&linha_link(
        &t!("dash.nav.modelos"),
        &t!("dash.ia.modelos_desc"),
        Destino::IaModelos,
    ));
    g.add(&linha_link_resumo(
        &t!("dash.nav.nuvem"),
        &t!("dash.ia.nuvem_desc"),
        Destino::IaNuvem,
        || {
            if conf::get_bool("nuvem", false) {
                t!("dash.ia.nuvem_ligada").to_string()
            } else {
                t!("dash.ia.nuvem_desligada").to_string()
            }
        },
    ));
    g
}

fn conhecimento() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.ia.conhecimento_titulo"),
        Some(&t!("dash.ia.conhecimento_desc")),
    );
    g.add(&linha_link(
        &t!("dash.nav.assistente"),
        &t!("dash.ia.assistente_pagina_desc"),
        Destino::IaAssistente,
    ));
    g.add(&linha_link(
        &t!("dash.nav.documentos"),
        &t!("dash.ia.documentos_desc"),
        Destino::IaDocumentos,
    ));
    g.add(&linha_link(
        &t!("dash.nav.agentes"),
        &t!("dash.ia.agentes_desc"),
        Destino::IaAgentes,
    ));
    g
}
