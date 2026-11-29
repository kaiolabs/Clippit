//! "Entrar com …" (OpenRouter): o provedor autoriza pelo navegador e o Clippit guarda a chave que ele devolve.
//!
//! O `clippit-correct --provedor-entrar` fala em duas etapas: o primeiro processo abre o navegador e espera o
//! retorno (`navegador`, `aguardando`, `ok`). Se o retorno não chega, termina com `colar_codigo`; aí a pessoa
//! cola o código da página e um segundo processo (`--codigo`) conclui (`ok` ou `erro`).

use super::apresentacao::titulo_provedor;
use super::widgets::{abrir_url, botao, linha};
use super::Contexto;
use crate::ui::backend::stream;
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// As peças da linha e o que a conversa com o `clippit-correct` já disse.
struct Pecas {
    linha: adw::ActionRow,
    abrir: gtk::Button,
    entrar: gtk::Button,
    codigo: adw::EntryRow,
    /// A página de autorização, para quem o navegador não abriu sozinho.
    pagina: RefCell<Option<String>>,
    /// O programa já disse como terminou ("ok", "erro" ou "colar_codigo"); sem isso, a linha avisa que ele parou.
    respondeu: Cell<bool>,
}

impl Pecas {
    /// Mostra na linha o que cada evento quer dizer. `ao_conectar` roda quando a chave foi guardada.
    fn receber(&self, ev: &Value, ao_conectar: impl FnOnce()) {
        let guardar_pagina = |url: Option<&str>| {
            *self.pagina.borrow_mut() = url.filter(|u| u.starts_with("https://")).map(String::from);
            self.abrir.set_visible(self.pagina.borrow().is_some());
        };
        match ev["estado"].as_str() {
            Some("navegador") => {
                guardar_pagina(ev["url"].as_str());
                self.linha
                    .set_subtitle("Abrimos o navegador. Termine lá e volte aqui.");
            }
            Some("aguardando") => self
                .linha
                .set_subtitle("Esperando você autorizar no navegador…"),
            Some("colar_codigo") => {
                self.respondeu.set(true);
                guardar_pagina(ev["url"].as_str());
                self.codigo.set_visible(true);
                self.codigo.grab_focus();
                self.linha
                    .set_subtitle("Autorize na página e cole o código abaixo.");
            }
            Some("ok") => {
                self.respondeu.set(true);
                self.codigo.set_visible(false);
                self.linha.set_subtitle("Conectado");
                ao_conectar();
            }
            Some("erro") => {
                self.respondeu.set(true);
                self.linha
                    .set_subtitle(ev["erro"].as_str().unwrap_or("Não consegui entrar"));
            }
            _ => {}
        }
    }

    fn comecar(&self) {
        self.respondeu.set(false);
        self.entrar.set_sensitive(false);
        self.codigo.set_sensitive(false);
        self.linha.set_subtitle("Conectando…");
    }

    fn terminar(&self) {
        self.entrar.set_sensitive(true);
        self.codigo.set_sensitive(true);
        if !self.respondeu.get() {
            self.linha
                .set_subtitle("O login parou antes de terminar. Tente de novo.");
        }
    }
}

pub(super) fn montar(exp: &adw::ExpanderRow, p: &Value, ctx: &Contexto) {
    let id = p["id"].as_str().unwrap_or("").to_string();
    let linha_entrar = linha(
        &format!("Entrar com {}", titulo_provedor(p)),
        "Autoriza pelo navegador, sem precisar copiar a chave",
    );
    let abrir = botao("Abrir a página");
    abrir.set_visible(false);
    let entrar = botao("Entrar");
    linha_entrar.add_suffix(&abrir);
    linha_entrar.add_suffix(&entrar);
    exp.add_row(&linha_entrar);
    let codigo = adw::EntryRow::new();
    codigo.set_title("Cole o código da página");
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
    // Os cliques só guardam referências fracas às peças (elas guardam os botões): quem as mantém vivas é a
    // memória, até a lista ser refeita. Uma conversa em andamento guarda as peças até acabar.
    ctx.memoria.guardar_pecas(pecas.clone());
    let fracas = Rc::downgrade(&pecas);

    // Chave guardada: o teste antigo não vale mais e a lista mostra a chave abreviada.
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

    codigo.connect_apply(move |campo| {
        let colado = campo.text().trim().to_string();
        if colado.is_empty() {
            return;
        }
        if let Some(pecas) = fracas.upgrade() {
            conversar(
                &pecas,
                &["--provedor-entrar", &id, "--codigo", &colado],
                &ao_conectar,
            );
        }
    });
}

/// Começa uma conversa com o `clippit-correct --provedor-entrar` e leva o que ele diz para a linha.
fn conversar(pecas: &Rc<Pecas>, argumentos: &[&str], ao_conectar: &Rc<dyn Fn()>) {
    pecas.comecar();
    let (pecas_fim, pecas, ao_conectar) = (pecas.clone(), pecas.clone(), ao_conectar.clone());
    stream(
        argumentos,
        move |linha| pecas.receber(&parse_json_resposta(linha), || ao_conectar()),
        move |_| pecas_fim.terminar(),
    );
}
