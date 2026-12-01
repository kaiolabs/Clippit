//! "Entrar com …" (OpenRouter): autorização pelo navegador.

use super::apresentacao::titulo_provedor;
use super::widgets::{abrir_url, botao, linha};
use super::Contexto;
use crate::ui::backend::stream;
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Pecas {
    linha: adw::ActionRow,
    abrir: gtk::Button,
    entrar: gtk::Button,
    codigo: adw::EntryRow,
    pagina: RefCell<Option<String>>,
    respondeu: Cell<bool>,
}

impl Pecas {
    fn receber(&self, ev: &Value, ao_conectar: impl FnOnce()) {
        let guardar_pagina = |url: Option<&str>| {
            *self.pagina.borrow_mut() = url.filter(|u| u.starts_with("https://")).map(String::from);
            self.abrir.set_visible(self.pagina.borrow().is_some());
        };
        match ev["estado"].as_str() {
            Some("navegador") => {
                guardar_pagina(ev["url"].as_str());
                self.linha.set_subtitle(&t!("dash.nuvem.oauth_navegador"));
            }
            Some("aguardando") => self.linha.set_subtitle(&t!("dash.nuvem.oauth_aguardando")),
            Some("colar_codigo") => {
                self.respondeu.set(true);
                guardar_pagina(ev["url"].as_str());
                self.codigo.set_visible(true);
                self.codigo.grab_focus();
                self.linha
                    .set_subtitle(&t!("dash.nuvem.oauth_colar_instrucao"));
            }
            Some("ok") => {
                self.respondeu.set(true);
                self.codigo.set_visible(false);
                self.linha.set_subtitle(&t!("dash.nuvem.oauth_conectado"));
                ao_conectar();
            }
            Some("erro") => {
                self.respondeu.set(true);
                let msg = ev["erro"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| t!("dash.nuvem.oauth_erro_entrar").into());
                self.linha.set_subtitle(&msg);
            }
            _ => {}
        }
    }

    fn comecar(&self) {
        self.respondeu.set(false);
        self.entrar.set_sensitive(false);
        self.codigo.set_sensitive(false);
        self.linha.set_subtitle(&t!("dash.nuvem.oauth_conectando"));
    }

    fn terminar(&self) {
        self.entrar.set_sensitive(true);
        self.codigo.set_sensitive(true);
        if !self.respondeu.get() {
            self.linha
                .set_subtitle(&t!("dash.nuvem.oauth_interrompido"));
        }
    }
}

pub(super) fn montar(exp: &adw::ExpanderRow, p: &Value, ctx: &Contexto) {
    let id = p["id"].as_str().unwrap_or("").to_string();
    let titulo = t!("dash.nuvem.oauth_titulo", nome = titulo_provedor(p));
    let linha_entrar = linha(&titulo, &t!("dash.nuvem.oauth_desc"));
    let abrir = botao(&t!("dash.nuvem.oauth_abrir"));
    abrir.set_visible(false);
    let entrar = botao(&t!("dash.nuvem.oauth_entrar"));
    linha_entrar.add_suffix(&abrir);
    linha_entrar.add_suffix(&entrar);
    exp.add_row(&linha_entrar);
    let codigo = adw::EntryRow::new();
    codigo.set_title(&t!("dash.nuvem.oauth_colar"));
    codigo.set_show_apply_button(true);
    codigo.set_visible(false);
    exp.add_row(&codigo);

    let pecas = Rc::new(Pecas {
        linha: linha_entrar,
        abrir: abrir.clone(),
        entrar: entrar.clone(),
        codigo: codigo.clone(),
        pagina: RefCell::new(None),
        respondeu: Cell::new(false),
    });
    ctx.memoria.guardar_pecas(pecas.clone());
    let fracas = Rc::downgrade(&pecas);

    let ao_conectar: Rc<dyn Fn()> = {
        let (memoria, atualizar, id) = (ctx.memoria.clone(), ctx.atualizar.clone(), id.clone());
        Rc::new(move || {
            memoria.esquecer_teste(&id);
            atualizar();
        })
    };

    abrir.connect_clicked({
        let fracas = fracas.clone();
        move |_| {
            let Some(pecas) = fracas.upgrade() else {
                return;
            };
            let url = pecas.pagina.borrow().clone();
            if let Some(url) = url {
                abrir_url(&url);
            }
        }
    });

    entrar.connect_clicked({
        let (fracas, ao_conectar, id) = (fracas.clone(), ao_conectar.clone(), id.clone());
        move |_| {
            if let Some(pecas) = fracas.upgrade() {
                conversar(&pecas, &["--provedor-entrar", &id], &ao_conectar);
            }
        }
    });

    let id_codigo = id.clone();
    codigo.connect_apply(move |campo| {
        let colado = campo.text().trim().to_string();
        if colado.is_empty() {
            return;
        }
        if let Some(pecas) = fracas.upgrade() {
            conversar(
                &pecas,
                &["--provedor-entrar", &id_codigo, "--codigo", &colado],
                &ao_conectar,
            );
        }
    });
}

fn conversar(pecas: &Rc<Pecas>, argumentos: &[&str], ao_conectar: &Rc<dyn Fn()>) {
    pecas.comecar();
    let (pecas_fim, pecas, ao_conectar) = (pecas.clone(), pecas.clone(), ao_conectar.clone());
    stream(
        argumentos,
        {
            let pecas = pecas.clone();
            let ao_conectar = ao_conectar.clone();
            move |linha| {
                pecas.receber(&parse_json_resposta(linha), {
                    let ao_conectar = ao_conectar.clone();
                    move || ao_conectar()
                });
            }
        },
        move |_| pecas_fim.terminar(),
    );
}
