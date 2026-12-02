//! "Testar conexão": o botão, o resultado em um selo e a mensagem do provedor.

use super::apresentacao::{selo_teste, subtitulo_teste, EstadoTeste, Teste, Tom};
use super::widgets::{botao, linha, pintar_selo, selo};
use super::Contexto;
use crate::ui::backend::run_async;
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::rc::Rc;

struct Pecas {
    linha: adw::ActionRow,
    selo: gtk::Label,
    botao: gtk::Button,
}

fn desenhar(pecas: &Pecas, p: &Value, teste: Option<&Teste>) {
    pecas.linha.set_subtitle(&subtitulo_teste(teste, p));
    match selo_teste(teste) {
        Some((texto, tom)) => {
            pintar_selo(&pecas.selo, &texto, tom);
            pecas.selo.set_visible(true);
        }
        None => pecas.selo.set_visible(false),
    }
    pecas
        .botao
        .set_sensitive(teste.map(|t| t.estado) != Some(EstadoTeste::Rodando));
}

pub(super) fn montar(exp: &adw::ExpanderRow, p: &Value, ctx: &Contexto) {
    let id = p["id"].as_str().unwrap_or("").to_string();
    let linha_do_teste = linha(&t!("dash.nuvem.teste_titulo"), "");
    let resultado = selo("", Tom::Neutro);
    let testar = botao(&t!("dash.nuvem.teste_botao"));
    linha_do_teste.add_suffix(&resultado);
    linha_do_teste.add_suffix(&testar);
    exp.add_row(&linha_do_teste);

    let pecas = Rc::new(Pecas {
        linha: linha_do_teste,
        selo: resultado,
        botao: testar.clone(),
    });
    ctx.memoria.guardar_pecas(pecas.clone());
    ctx.memoria.registrar_desenho(&id, {
        let (pecas, memoria) = (Rc::downgrade(&pecas), Rc::downgrade(&ctx.memoria));
        let (id, p) = (id.clone(), p.clone());
        Rc::new(move || {
            if let (Some(pecas), Some(memoria)) = (pecas.upgrade(), memoria.upgrade()) {
                desenhar(&pecas, &p, memoria.teste(&id).as_ref());
            }
        })
    });
    ctx.memoria.redesenhar(&id);

    testar.connect_clicked({
        let memoria = ctx.memoria.clone();
        move |_| {
            memoria.definir_teste(&id, Teste::rodando());
            memoria.redesenhar(&id);
            let (memoria, id_resposta) = (memoria.clone(), id.clone());
            run_async(&["--provedor-testar", &id], move |saida| {
                let teste = Teste::do_backend(&parse_json_resposta(&saida));
                memoria.definir_teste(&id_resposta, teste);
                memoria.redesenhar(&id_resposta);
            });
        }
    });
}
