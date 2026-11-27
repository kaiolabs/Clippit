//! O corpo de um provedor de chave de API ou de um servidor local: a chave, entrar com a conta, testar a
//! conexão, escolher os modelos e (nos que a pessoa cadastrou) remover.

use super::apresentacao::{texto, titulo_provedor};
use super::dialogos::{confirmar, Pergunta};
use super::seletor::escolher_do_provedor;
use super::widgets::{botao, botao_perigo, linha, linha_aviso};
use super::{chave, oauth, teste, Contexto};
use crate::ui::backend::run_async;
use crate::ui::conf;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;

pub(super) fn montar(exp: &adw::ExpanderRow, p: &Value, ctx: &Contexto) {
    if let Some(aviso) = texto(p, "aviso") {
        exp.add_row(&linha_aviso(aviso));
    }
    let precisa_chave = p["precisa_chave"].as_bool() == Some(true);
    if precisa_chave {
        chave::montar(exp, p, ctx);
    }
    if p["oauth"].as_bool() == Some(true) {
        oauth::montar(exp, p, ctx);
    }
    // Sem chave não há o que testar: a linha da chave já diz o que fazer primeiro.
    if !precisa_chave || p["tem_chave"].as_bool() == Some(true) {
        teste::montar(exp, p, ctx);
    }
    if p["id"].as_str() == Some("openrouter") {
        exp.add_row(&linha_coleta());
    }
    exp.add_row(&linha_modelos(p));
    if p["personalizado"].as_bool() == Some(true) {
        exp.add_row(&linha_remover(p, ctx));
    }
}

/// Escolher o modelo de cada tarefa neste provedor.
fn linha_modelos(p: &Value) -> adw::ActionRow {
    let modelos = linha("Modelos", "Escolha o modelo de cada tarefa");
    let escolher = botao("Escolher…");
    let p = p.clone();
    escolher.connect_clicked(move |b| escolher_do_provedor(b, &p));
    modelos.add_suffix(&escolher);
    modelos
}

/// Só do OpenRouter: pedir aos provedores dele que não guardem o que for enviado.
fn linha_coleta() -> adw::ActionRow {
    let coleta = linha(
        "Só provedores que não guardam meus dados",
        "Alguns modelos gratuitos podem sumir quando isso está ligado",
    );
    let interruptor = gtk::Switch::new();
    interruptor.set_active(conf::get_bool("openrouter_negar_coleta", false));
    interruptor.set_valign(gtk::Align::Center);
    interruptor.connect_active_notify(|s| {
        conf::set(
            "openrouter_negar_coleta",
            if s.is_active() { "true" } else { "false" },
        );
    });
    coleta.add_suffix(&interruptor);
    coleta.set_activatable_widget(Some(&interruptor));
    coleta
}

/// Tirar da lista um provedor que a pessoa cadastrou (a chave guardada dele vai junto).
fn linha_remover(p: &Value, ctx: &Contexto) -> adw::ActionRow {
    let remover = linha(
        "Remover provedor",
        "Some da lista, e a chave guardada dele também",
    );
    let botao_remover = botao_perigo("Remover…");
    let (id, nome, ctx) = (
        p["id"].as_str().unwrap_or("").to_string(),
        titulo_provedor(p),
        ctx.clone(),
    );
    botao_remover.connect_clicked(move |origem| {
        let titulo = format!("Remover o provedor {nome}?");
        let pergunta = Pergunta {
            titulo: &titulo,
            texto: "Ele some da lista e a chave guardada dele é apagada. Você pode cadastrar de novo depois.",
            comando: None,
            botao_ok: "Remover",
            perigoso: true,
        };
        let (id, ctx) = (id.clone(), ctx.clone());
        confirmar(origem, &pergunta, move || {
            ctx.memoria.esquecer_teste(&id);
            let atualizar = ctx.atualizar.clone();
            run_async(&["--provedor-remover", &id], move |_| atualizar());
        });
    });
    remover.add_suffix(&botao_remover);
    remover
}
