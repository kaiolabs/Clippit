//! QA visual da página Cofre (estados extras além do desenho padrão do painel).

use super::formulario;
use super::ipc::ClienteCofre;
use super::page::create_page_for_teste;
use super::testes::DaemonFalso;
use crate::ui::qa_visual::{bombear, salvar, salvar_tela};
use adw::prelude::*;
use clippit_ipc::secret::Secret;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

fn janela_com_pagina(
    largura: i32,
    altura: i32,
    cliente: ClienteCofre,
) -> (adw::Window, std::rc::Rc<super::contexto::ContextoUi>) {
    let janela = adw::Window::builder()
        .default_width(largura)
        .default_height(altura)
        .build();
    janela.add_css_class("clippit-dashboard");
    let (conteudo, ctx) = create_page_for_teste(cliente);
    janela.set_content(Some(&conteudo));
    janela.present();
    bombear(2500);
    (janela, ctx)
}

fn gravar_tela(janela: &adw::Window, pasta: &str, prefixo: &str, nome: &str) {
    salvar_tela(janela, pasta, prefixo, &format!("privacidade-cofre-{nome}"));
}

fn gravar_dialogo(janela: &adw::Window, pasta: &str, prefixo: &str, nome: &str) {
    janela.add_css_class("clippit-dashboard");
    janela.present();
    bombear(400);
    let arquivo = format!("{pasta}/{prefixo}-privacidade-cofre-{nome}.png");
    assert!(salvar(janela, &arquivo), "não desenhou {arquivo}");
}

pub(crate) fn desenhar(pasta: &str, prefixo: &str, largura: i32, altura: i32) {
    let daemon = DaemonFalso::subir();
    let cliente = ClienteCofre::com_caminho(&daemon.nome);
    let (j, _ctx) = janela_com_pagina(largura, altura, cliente.clone());
    gravar_tela(&j, pasta, prefixo, "sem");
    j.close();

    cliente.criar(Secret::new("senha-teste-qa")).ok();
    cliente.travar().ok();
    let (j, _) = janela_com_pagina(largura, altura, cliente.clone());
    gravar_tela(&j, pasta, prefixo, "travado");
    j.close();

    cliente.destravar(Secret::new("senha-teste-qa")).ok();
    let nomes = [
        t!("dash.cofre.qa_item_a"),
        t!("dash.cofre.qa_item_b"),
        t!("dash.cofre.qa_item_c"),
        t!("dash.cofre.qa_item_d"),
    ];
    for (i, nome) in nomes.iter().enumerate() {
        let _ = cliente.adicionar_texto(
            Secret::new(format!("sample-{}", i + 1)),
            nome.as_ref(),
            if i % 2 == 0 { "manual" } else { "historico" },
        );
    }
    let (j, ctx) = janela_com_pagina(largura, altura, cliente.clone());
    if let Some(primeiro) = cliente.listar().ok().and_then(|v| v.into_iter().next()) {
        ctx.aplicar_revelado_local(&primeiro.id, "sample-revealed-for-qa");
    }
    gravar_tela(&j, pasta, prefixo, "aberto");
    j.close();

    cliente.travar().ok();
    cliente.destravar(Secret::new("senha-teste-qa")).ok();
    for id in cliente.listar().unwrap_or_default() {
        let _ = cliente.remover(&id.id);
    }
    let (j, _) = janela_com_pagina(largura, altura, cliente.clone());
    gravar_tela(&j, pasta, prefixo, "vazio");
    j.close();

    drop(daemon);
    let morto = ClienteCofre::com_caminho(format!(
        "/tmp/clippit-qa-cofre-morto-{}.sock",
        std::process::id()
    ));
    let (j, _) = janela_com_pagina(largura, altura, morto);
    gravar_tela(&j, pasta, prefixo, "fora-do-ar");
    j.close();

    let ancora = adw::Window::new();
    ancora.add_css_class("clippit-dashboard");
    ancora.set_default_size(largura, altura);
    ancora.present();
    let j_criar = formulario::janela_qa_senhas(
        &t!("dash.cofre.group_create"),
        &t!("dash.cofre.create_dots"),
        &[
            &t!("dash.cofre.passphrase"),
            &t!("dash.cofre.passphrase_confirm"),
        ],
    );
    gravar_dialogo(&j_criar, pasta, prefixo, "criar");
    j_criar.close();
    let j_des = formulario::janela_qa_senhas(
        &t!("dash.cofre.group_unlock"),
        &t!("dash.cofre.unlock_dots"),
        &[&t!("dash.cofre.passphrase")],
    );
    gravar_dialogo(&j_des, pasta, prefixo, "destravar");
    j_des.close();
    let j_guardar = formulario::janela_qa_guardar_texto();
    gravar_dialogo(&j_guardar, pasta, prefixo, "guardar");
    j_guardar.close();
    ancora.close();

    super::regras_qa::desenhar(pasta, prefixo, largura, altura);
}
