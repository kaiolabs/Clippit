//! QA visual da escolha de modelo de cada função: a página Inteligência artificial com modelos escolhidos e
//! avisos, e o conteúdo do menu do modelo (desenhado dentro de uma janela, porque um popover é outra superfície e
//! não sai na imagem).

use super::dados::FUNCOES;
use super::{popover, Contexto};
use crate::ui::kit::ajustes::salvar_conf_varios;
use crate::ui::qa_visual::{bombear, salvar_tela};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::rc::Rc;

const PASTA_MODELOS: &str = "/home/exemplo/.local/share/clippit/modelos";

fn caminho(arquivo: &str) -> String {
    format!("{PASTA_MODELOS}/{arquivo}")
}

fn modelos_do_computador() -> Value {
    json!({
        "placas": ["nvidia"],
        "catalogo": [
            {"arquivo": "Qwen3.5-4B-Q4_K_M.gguf", "nome": "Qwen 3.5 4B"},
            {"arquivo": "Qwen3.5-0.8B-Q4_K_M.gguf", "nome": "Qwen 3.5 0.8B"}
        ],
        "locais": [
            {"arquivo": "Qwen3.5-4B-Q4_K_M.gguf", "caminho": caminho("Qwen3.5-4B-Q4_K_M.gguf"), "mb": 2662, "tipo": "texto"},
            {"arquivo": "Qwen3.5-0.8B-Q4_K_M.gguf", "caminho": caminho("Qwen3.5-0.8B-Q4_K_M.gguf"), "mb": 732, "tipo": "texto"},
            {"arquivo": "gemma-3-12b-it-Q4_K_M.gguf", "caminho": caminho("gemma-3-12b-it-Q4_K_M.gguf"), "mb": 7300, "tipo": "texto"},
            {"arquivo": "mmproj-qwen.gguf", "caminho": caminho("mmproj-qwen.gguf"), "mb": 900, "tipo": "visao"}
        ],
        "escolhidos": {
            "gpu": caminho("Qwen3.5-4B-Q4_K_M.gguf"),
            "cpu": caminho("Qwen3.5-0.8B-Q4_K_M.gguf")
        }
    })
}

/// Quais programas respondem rápido: os dois que trabalham sozinho (Claude Code e Codex) levam vários segundos.
fn provedores_rapidos() -> HashMap<String, bool> {
    HashMap::from([
        ("cli-claude".to_string(), false),
        ("cli-codex".to_string(), false),
        ("openrouter".to_string(), true),
    ])
}

fn contexto() -> Rc<Contexto> {
    Contexto::com_dados(modelos_do_computador(), provedores_rapidos())
}

/// Grava o que a cena precisa no `corretor.conf` do ambiente de QA.
fn gravar(extra: &[(&str, &str)]) {
    let modelo_local = caminho("Qwen3.5-4B-Q4_K_M.gguf");
    let mut valores: Vec<(&str, &str)> = vec![
        ("ia", "true"),
        ("ia_chat", "true"),
        ("ia_acoes", "true"),
        ("ia_assistente", "true"),
        ("ia_corretor", "true"),
        ("ia_doutor", "true"),
        ("modelo_chat", "cli-claude:claude-haiku-4-5-20251001"),
        ("esforco_chat", "medium"),
        ("acesso_chat", "perguntar"),
        ("modo_chat", "conversa"),
        ("modelo_acoes", modelo_local.as_str()),
        ("modelo_assistente", ""),
        ("modelo_corretor", "cli-codex:padrao"),
        ("esforco_corretor", ""),
        (
            "modelo_doutor",
            "openrouter:meta-llama/llama-3.3-70b-instruct:free",
        ),
        ("esforco_doutor", ""),
        ("nuvem", "true"),
    ];
    valores.extend_from_slice(extra);
    salvar_conf_varios(&valores);
}

/// Os níveis de esforço que o seletor de modelos guarda no cache: sem eles o menu do Chat não mostra as pílulas.
fn guardar_esforcos_do_claude() {
    let Some(cache) = dirs::cache_dir() else {
        return;
    };
    let pasta = cache.join("clippit");
    let _ = std::fs::create_dir_all(&pasta);
    let lista = json!({
        "modelos": [
            {"id": "claude-haiku-4-5-20251001", "esforcos": ["low", "medium", "high"]}
        ]
    });
    let _ = std::fs::write(pasta.join("modelos-cli-claude.json"), lista.to_string());
}

/// Volta ao que o ambiente de QA tinha antes (as demais cenas esperam a configuração de fábrica).
fn restaurar() {
    salvar_conf_varios(&[
        ("ia", "true"),
        ("nuvem", "false"),
        ("modelo_chat", ""),
        ("modelo_acoes", ""),
        ("modelo_assistente", ""),
        ("modelo_corretor", ""),
        ("modelo_doutor", ""),
        ("esforco_chat", ""),
        ("ia_doutor", "true"),
    ]);
    if let Some(cache) = dirs::cache_dir() {
        let _ = std::fs::remove_file(cache.join("clippit").join("modelos-cli-claude.json"));
    }
}

fn janela(conteudo: &impl IsA<gtk::Widget>, largura: i32, altura: i32) -> adw::Window {
    let janela = adw::Window::builder()
        .title(&*t!("dash.ia.funcoes_titulo"))
        .default_width(largura)
        .default_height(altura)
        .build();
    janela.add_css_class("clippit-dashboard");
    janela.set_content(Some(conteudo));
    janela
}

fn desenhar_pagina(
    ctx: Rc<Contexto>,
    nome: &str,
    pasta: &str,
    prefixo: &str,
    largura: i32,
    altura: i32,
) {
    let pagina = crate::ui::ia::pagina_com(ctx);
    let j = janela(&pagina, largura, altura);
    j.present();
    bombear(1200);
    salvar_tela(&j, pasta, prefixo, nome);
    j.close();
    bombear(150);
}

fn desenhar_menu(
    ctx: Rc<Contexto>,
    funcao: usize,
    nome: &str,
    pasta: &str,
    prefixo: &str,
    largura: i32,
    altura: i32,
) {
    let ancora = gtk::Label::new(None);
    let corpo = popover::corpo(&ctx, FUNCOES[funcao], ancora.upcast_ref(), Rc::new(|| {}));
    // Num popover de verdade o fundo é o do `popover > contents`; aqui, um cartão faz o mesmo papel.
    let cartao = gtk::Box::new(gtk::Orientation::Vertical, 0);
    cartao.add_css_class("clip-card");
    cartao.set_halign(gtk::Align::Center);
    cartao.set_valign(gtk::Align::Start);
    cartao.set_margin_top(24);
    cartao.append(&corpo);
    let j = janela(&cartao, largura, altura);
    j.present();
    bombear(900);
    salvar_tela(&j, pasta, prefixo, nome);
    j.close();
    bombear(150);
}

/// Todas as cenas desta tela. Chamada pelo `qa_visual` do painel.
pub(crate) fn desenhar(pasta: &str, prefixo: &str, largura: i32, altura: i32) {
    guardar_esforcos_do_claude();

    // A nuvem ligada, com o Corretor num programa lento (faixa de aviso) e o Chat com esforço.
    gravar(&[]);
    desenhar_pagina(contexto(), "ia-funcoes", pasta, prefixo, largura, altura);

    // A nuvem desligada: toda função que usa um modelo de nuvem avisa que não vai responder.
    gravar(&[("nuvem", "false")]);
    desenhar_pagina(
        contexto(),
        "ia-funcoes-nuvem-desligada",
        pasta,
        prefixo,
        largura,
        altura,
    );

    // Uma função desligada não avisa; com a IA toda desligada tudo fica cinza.
    gravar(&[
        ("nuvem", "false"),
        ("ia_corretor", "false"),
        ("ia", "false"),
    ]);
    desenhar_pagina(
        contexto(),
        "ia-funcoes-ia-desligada",
        pasta,
        prefixo,
        largura,
        altura,
    );

    // O menu do Chat (modelo de nuvem com esforço) e o das Ações no texto (arquivo do computador).
    gravar(&[]);
    desenhar_menu(
        contexto(),
        0,
        "ia-funcoes-menu-chat",
        pasta,
        prefixo,
        largura,
        altura,
    );
    desenhar_menu(
        contexto(),
        1,
        "ia-funcoes-menu-acoes",
        pasta,
        prefixo,
        largura,
        altura,
    );
    // O Corretor não oferece o modelo lento do Chat; o padrão aparece marcado.
    gravar(&[("modelo_corretor", "")]);
    desenhar_menu(
        contexto(),
        3,
        "ia-funcoes-menu-corretor",
        pasta,
        prefixo,
        largura,
        altura,
    );

    // Os modelos do computador ainda estão sendo procurados.
    desenhar_menu(
        Contexto::sem_dados(),
        2,
        "ia-funcoes-menu-procurando",
        pasta,
        prefixo,
        largura,
        altura,
    );

    restaurar();
}
