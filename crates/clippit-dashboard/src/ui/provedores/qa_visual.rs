//! QA visual das telas do Dev B com dados falsos (nuvem, modelos, agentes).

use super::pagina::montar_pagina_fixture;
use super::projetos::{gravar, Projeto};
use crate::ui::agentes_externos::montar_pagina_fixture as agentes_fixture;
use crate::ui::kit::nav::{self, Destino};
use crate::ui::qa_visual::{bombear, salvar, salvar_tela};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::{json, Value};
use std::rc::Rc;

const PROVEDORES: &str = include_str!("../../../tests/fixtures/provedores.json");

fn preparar_projetos_qa() {
    let _ = gravar(&[
        Projeto {
            caminho: "/home/exemplo/aplicativo".into(),
            nome: "Aplicativo exemplo".into(),
            ..Default::default()
        },
        Projeto {
            caminho: "/home/exemplo/site".into(),
            nome: "Site exemplo".into(),
            ..Default::default()
        },
    ]);
}

fn dados_populados() -> Value {
    let mut dados: Value = serde_json::from_str(PROVEDORES).expect("fixture de provedores");
    dados["projetos"] = json!([
        {
            "caminho": "/home/exemplo/aplicativo",
            "nome": "Aplicativo exemplo"
        },
        {
            "caminho": "/home/exemplo/site",
            "nome": "Site exemplo"
        }
    ]);
    dados
}

fn dados_erro_uso() -> Value {
    let mut dados = dados_populados();
    dados["uso_hoje"] = Value::Null;
    dados
}

fn expandir_provedores(widget: &gtk::Widget) {
    fn percorrer(w: &gtk::Widget) {
        if let Some(row) = w.downcast_ref::<adw::ExpanderRow>() {
            row.set_expanded(true);
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            percorrer(&f);
            filho = f.next_sibling();
        }
    }
    percorrer(widget);
}

fn janela_com_pagina(
    titulo: &str,
    dados: Value,
    nuvem: bool,
    largura: i32,
    altura: i32,
) -> adw::Window {
    let win = adw::Window::builder()
        .title(titulo)
        .default_width(largura)
        .default_height(altura)
        .build();
    win.add_css_class("clippit-dashboard");
    let pagina = montar_pagina_fixture(dados, nuvem);
    win.set_content(Some(&pagina));
    win
}

fn expandir_expansores(widget: &gtk::Widget) {
    fn percorrer(w: &gtk::Widget) {
        if let Some(row) = w.downcast_ref::<adw::ExpanderRow>() {
            row.set_expanded(true);
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            percorrer(&f);
            filho = f.next_sibling();
        }
    }
    percorrer(widget);
}

/// Cenas extras: nuvem, modelos (baixar aberto) e agentes ligado/desligado.
pub(crate) fn desenhar_nuvem(
    painel: &adw::Window,
    pasta: &str,
    prefixo: &str,
    largura: i32,
    altura: i32,
) {
    preparar_projetos_qa();
    let titulo_nuvem = t!("dash.nuvem.grupo_titulo");
    let ligada = janela_com_pagina(&titulo_nuvem, dados_populados(), true, largura, altura);
    ligada.present();
    if let Some(c) = ligada.content() {
        expandir_provedores(&c);
    }
    bombear(1500);
    salvar_tela(&ligada, pasta, prefixo, "ia-nuvem-ligada");
    ligada.close();
    bombear(200);

    let erro = janela_com_pagina(&titulo_nuvem, dados_erro_uso(), true, largura, altura);
    erro.present();
    bombear(1000);
    salvar_tela(&erro, pasta, prefixo, "ia-nuvem-erro");
    erro.close();

    let formulario = janela_com_pagina(&titulo_nuvem, dados_populados(), true, largura, altura);
    formulario.present();
    bombear(400);
    let stub = Rc::new(|| ());
    super::formulario::abrir_qa(&formulario, stub);
    bombear(500);
    let arquivo = format!("{pasta}/{prefixo}-ia-nuvem-adicionar.png");
    if let Some(dialogo) = gtk::Window::list_toplevels()
        .into_iter()
        .find_map(|w| w.downcast::<adw::Window>().ok())
        .filter(|w| {
            w.is_visible()
                && w.upcast_ref::<gtk::Widget>() != formulario.upcast_ref::<gtk::Widget>()
        })
    {
        let mut gravou = salvar(&dialogo, &arquivo);
        for _ in 0..4 {
            if gravou {
                break;
            }
            bombear(400);
            gravou = salvar(&dialogo, &arquivo);
        }
        println!("qa_visual: {arquivo}");
        dialogo.close();
    } else {
        println!("qa_visual: SEM DESENHO {arquivo}");
    }
    formulario.close();
    bombear(200);

    nav::ir_para(Destino::IaModelos);
    bombear(900);
    if let Some(c) = painel.content() {
        expandir_expansores(&c);
    }
    bombear(400);
    salvar_tela(painel, pasta, prefixo, "ia-modelos-baixar");

    for (nome, ligado) in [("ia-agentes-ligado", true), ("ia-agentes-desligado", false)] {
        let j = adw::Window::builder()
            .title(&*t!("dash.agentes.grupo_titulo"))
            .default_width(largura)
            .default_height(altura)
            .build();
        j.add_css_class("clippit-dashboard");
        let pagina = agentes_fixture(ligado);
        j.set_content(Some(&pagina));
        j.present();
        bombear(800);
        salvar_tela(&j, pasta, prefixo, nome);
        j.close();
        bombear(150);
    }
}
