//! QA visual das telas do Dev B com dados falsos (nuvem, modelos, agentes).

use super::pagina::montar_pagina_fixture;
use super::projetos::{gravar, Projeto};
use crate::ui::agentes_externos::montar_pagina_fixture as agentes_fixture;
use crate::ui::kit::ajustes::salvar_conf_varios;
use crate::ui::modelos::montar_pagina_fixture as modelos_fixture;
use crate::ui::qa_visual::{bombear, salvar, salvar_tela};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

const PROVEDORES: &str = include_str!("../../../tests/fixtures/provedores.json");

fn preparar_projetos_qa() {
    let _ = gravar(&[
        Projeto {
            caminho: "/home/exemplo/aplicativo".into(),
            nome: t!("dash.nuvem.projetos_qa_app").into(),
            ..Default::default()
        },
        Projeto {
            caminho: "/home/exemplo/site".into(),
            nome: t!("dash.nuvem.projetos_qa_site").into(),
            ..Default::default()
        },
    ]);
}

/// Duas funções com o modelo de um provedor, para o grupo "Funções que usam um provedor" ter o que mostrar.
fn preparar_funcoes_qa() {
    salvar_conf_varios(&[
        ("ia", "true"),
        ("ia_chat", "true"),
        ("modelo_chat", "cli-claude:claude-haiku-4-5-20251001"),
        ("esforco_chat", "medium"),
        ("ia_doutor", "true"),
        (
            "modelo_doutor",
            "openrouter:meta-llama/llama-3.3-70b-instruct:free",
        ),
    ]);
}

/// Todas as funções com o modelo do computador: o grupo mostra que nenhuma usa um provedor.
fn limpar_funcoes_qa() {
    salvar_conf_varios(&[
        ("modelo_chat", ""),
        ("esforco_chat", ""),
        ("modelo_doutor", ""),
    ]);
}

fn dados_populados() -> Value {
    let mut dados: Value = serde_json::from_str(PROVEDORES).expect("fixture de provedores");
    dados["projetos"] = json!([
        {
            "caminho": "/home/exemplo/aplicativo",
            "nome": t!("dash.nuvem.projetos_qa_app").as_ref()
        },
        {
            "caminho": "/home/exemplo/site",
            "nome": t!("dash.nuvem.projetos_qa_site").as_ref()
        }
    ]);
    dados
}

fn dados_erro_uso() -> Value {
    let mut dados = dados_populados();
    dados["uso_hoje"] = Value::Null;
    dados
}

fn dados_modelos_qa() -> Value {
    json!({
        "llama": {"versao": "0.0.qa"},
        "placas": ["nvidia"],
        "catalogo": [
            {
                "id": "qa-a",
                "nome": t!("dash.modelos.qa_modelo_a").as_ref(),
                "nota": t!("dash.modelos.qa_nota_rapido").as_ref(),
                "mb": 520,
                "baixado": true,
                "arquivo": "qa-a.gguf",
                "tipo": "texto"
            },
            {
                "id": "qa-b",
                "nome": t!("dash.modelos.qa_modelo_b").as_ref(),
                "nota": t!("dash.modelos.qa_nota_equilibrio").as_ref(),
                "mb": 2100,
                "baixado": false,
                "arquivo": "qa-b.gguf",
                "tipo": "texto"
            },
            {
                "id": "qa-c",
                "nome": t!("dash.modelos.qa_modelo_c").as_ref(),
                "nota": t!("dash.modelos.qa_nota_maior").as_ref(),
                "mb": 4800,
                "baixado": false,
                "arquivo": "qa-c.gguf",
                "tipo": "texto"
            }
        ],
        "locais": [],
        "escolhidos": { "gpu": "", "cpu": "" }
    })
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

fn janela_modelos(data: Value, largura: i32, altura: i32) -> (adw::Window, gtk::Widget) {
    let win = adw::Window::builder()
        .title(&*t!("dash.modelos.baixar_titulo"))
        .default_width(largura)
        .default_height(altura)
        .build();
    win.add_css_class("clippit-dashboard");
    let pagina = modelos_fixture(data);
    win.set_content(Some(&pagina));
    (win, pagina)
}

fn expandir_recomendados(widget: &gtk::Widget) {
    fn percorrer(w: &gtk::Widget) {
        if let Some(row) = w.downcast_ref::<adw::ExpanderRow>() {
            if row.title().as_str() == t!("dash.modelos.recomendados_titulo") {
                row.set_expanded(true);
            }
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            percorrer(&f);
            filho = f.next_sibling();
        }
    }
    percorrer(widget);
}

fn simular_baixando(widget: &gtk::Widget, pct: &str) {
    let rotulo_baixar = t!("dash.modelos.btn_baixar");
    fn percorrer(w: &gtk::Widget, achado: &Cell<bool>, pct: &str, rotulo_baixar: &str) {
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            let label = b.label().unwrap_or_default();
            if b.is_sensitive() && label.as_str() == rotulo_baixar && !achado.get() {
                b.set_label(pct);
                b.set_sensitive(false);
                achado.set(true);
                return;
            }
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            percorrer(&f, achado, pct, rotulo_baixar);
            if achado.get() {
                return;
            }
            filho = f.next_sibling();
        }
    }
    percorrer(widget, &Cell::new(false), pct, rotulo_baixar.as_ref());
}

/// Cenas extras: nuvem, modelos e agentes.
pub(crate) fn desenhar_nuvem(
    _painel: &adw::Window,
    pasta: &str,
    prefixo: &str,
    largura: i32,
    altura: i32,
) {
    preparar_projetos_qa();
    preparar_funcoes_qa();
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

    // Como a página abre de verdade: nenhuma linha aberta, para ver tudo o que há de uma vez.
    let fechada = janela_com_pagina(&titulo_nuvem, dados_populados(), true, largura, altura);
    fechada.present();
    bombear(1200);
    salvar_tela(&fechada, pasta, prefixo, "ia-nuvem-resumo");
    fechada.close();
    bombear(200);

    // Nuvem desligada, mas há funções com modelo de provedor: a lista avisa que elas estão paradas.
    let desligada = janela_com_pagina(&titulo_nuvem, dados_populados(), false, largura, altura);
    desligada.present();
    bombear(1200);
    salvar_tela(&desligada, pasta, prefixo, "ia-nuvem-desligada");
    desligada.close();
    bombear(200);

    limpar_funcoes_qa();
    let vazia = janela_com_pagina(&titulo_nuvem, dados_populados(), true, largura, altura);
    vazia.present();
    bombear(1200);
    salvar_tela(&vazia, pasta, prefixo, "ia-nuvem-sem-funcoes");
    vazia.close();
    bombear(200);
    preparar_funcoes_qa();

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

    let (j_baixar, pagina_baixar) = janela_modelos(dados_modelos_qa(), largura, altura);
    j_baixar.present();
    expandir_recomendados(&pagina_baixar);
    bombear(1200);
    salvar_tela(&j_baixar, pasta, prefixo, "ia-modelos-baixar");
    j_baixar.close();
    bombear(200);

    let (j_dl, pagina_dl) = janela_modelos(dados_modelos_qa(), largura, altura);
    j_dl.present();
    expandir_recomendados(&pagina_dl);
    simular_baixando(&pagina_dl, "42%");
    bombear(800);
    salvar_tela(&j_dl, pasta, prefixo, "ia-modelos-baixando");
    j_dl.close();
    bombear(200);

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
    limpar_funcoes_qa();
}
