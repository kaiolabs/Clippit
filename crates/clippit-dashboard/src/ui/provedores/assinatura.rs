//! Claude Code e Codex: o programa, a conta e o botão do próximo passo (instalar, entrar, escolher modelos).
//!
//! O botão fica no cabeçalho da linha, à vista; as linhas de dentro mostram o andamento e os detalhes. O
//! que muda durante uma instalação ou um login passa pela `Memoria`, para uma atualização da lista no meio
//! não zerar a tela nem liberar um segundo clique.

use super::apresentacao::{texto, titulo_provedor};
use super::dialogos::{confirmar, Pergunta};
use super::seletor::escolher_do_provedor;
use super::tarefa::{
    botao_principal, texto_conta, texto_programa, url_de_login, Acao, Estado, Servico, Tarefa,
};
use super::widgets::{abrir_url, botao, botao_de_pagina, linha, linha_aviso};
use super::Contexto;
use crate::ui::backend::stream;
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

/// As peças que mudam enquanto o programa instala ou espera o login.
struct Pecas {
    principal: gtk::Button,
    programa: adw::ActionRow,
    conta: adw::ActionRow,
    abrir_login: gtk::Button,
    /// O que o botão principal faz agora (muda com o estado).
    acao: Cell<Option<Acao>>,
}

/// Põe nas linhas o que a memória sabe: o estado do programa mais a tarefa em andamento, se houver.
fn desenhar(pecas: &Pecas, cli: &Value, tarefa: Option<&Tarefa>) {
    match botao_principal(cli, tarefa) {
        Some(b) => {
            pecas.principal.set_label(&b.rotulo);
            pecas.principal.set_sensitive(b.acao.is_some());
            pecas.principal.set_visible(true);
            pecas.acao.set(b.acao);
        }
        None => {
            pecas.principal.set_visible(false);
            pecas.acao.set(None);
        }
    }
    pecas.programa.set_subtitle(&texto_programa(cli, tarefa));
    pecas.conta.set_subtitle(&texto_conta(cli, tarefa));
    pecas
        .abrir_login
        .set_visible(url_de_login(tarefa).is_some());
}

/// Monta o corpo da linha de uma assinatura e põe o botão do próximo passo no `cabecalho`.
pub(super) fn montar(exp: &adw::ExpanderRow, cabecalho: &gtk::Box, p: &Value, ctx: &Contexto) {
    let id = p["id"].as_str().unwrap_or("").to_string();
    let cli = p["cli"].clone();

    let programa = linha("Programa", "");
    let conta = linha("Conta", "");
    let abrir_login = botao("Abrir a página de login");
    abrir_login.set_visible(false);
    conta.add_suffix(&abrir_login);
    exp.add_row(&programa);
    exp.add_row(&conta);
    if let Some(aviso) = texto(p, "aviso") {
        exp.add_row(&linha_aviso(aviso));
    }
    if let Some(docs) = texto(&cli, "docs_url") {
        let site = linha("Site oficial", "Instruções de instalação e de uso");
        site.add_suffix(&botao_de_pagina("Abrir", docs));
        exp.add_row(&site);
    }

    let principal = botao("");
    cabecalho.append(&principal);
    let pecas = Rc::new(Pecas {
        principal: principal.clone(),
        programa,
        conta,
        abrir_login: abrir_login.clone(),
        acao: Cell::new(None),
    });
    // Os cliques e o desenho só guardam referências fracas às peças (elas guardam os botões): quem as
    // mantém vivas é a memória, até a lista ser refeita.
    ctx.memoria.guardar_pecas(pecas.clone());

    ctx.memoria.registrar_desenho(&id, {
        let (pecas, memoria) = (Rc::downgrade(&pecas), Rc::downgrade(&ctx.memoria));
        let (id, cli) = (id.clone(), cli.clone());
        Rc::new(move || {
            if let (Some(pecas), Some(memoria)) = (pecas.upgrade(), memoria.upgrade()) {
                desenhar(&pecas, &cli, memoria.tarefa(&id).as_ref());
            }
        })
    });
    ctx.memoria.redesenhar(&id);

    abrir_login.connect_clicked({
        let (memoria, id) = (ctx.memoria.clone(), id.clone());
        move |_| {
            if let Some(url) = memoria.tarefa(&id).and_then(|t| t.url) {
                abrir_url(&url);
            }
        }
    });
    principal.connect_clicked({
        // A linha é a dona do botão: se o clique a guardasse, nenhuma das duas sairia da memória.
        let (exp, pecas) = (exp.downgrade(), Rc::downgrade(&pecas));
        let (ctx, p) = (ctx.clone(), p.clone());
        move |b| {
            let (Some(exp), Some(pecas)) = (exp.upgrade(), pecas.upgrade()) else {
                return;
            };
            match pecas.acao.get() {
                Some(Acao::Instalar) => pedir_instalacao(b, &exp, &ctx, &p),
                Some(Acao::Entrar) => {
                    comecar(&exp, &ctx, p["id"].as_str().unwrap_or(""), Servico::Entrar)
                }
                Some(Acao::Modelos) => escolher_do_provedor(b, &p),
                Some(Acao::VerSite) => abrir_url(texto(&p["cli"], "docs_url").unwrap_or("")),
                None => {}
            }
        }
    });
}

/// Mostra o comando que vai rodar e só instala se a pessoa disser que sim.
fn pedir_instalacao(origem: &gtk::Button, exp: &adw::ExpanderRow, ctx: &Contexto, p: &Value) {
    let nome = titulo_provedor(p);
    let titulo = format!("Instalar o {nome}?");
    let comando = texto(&p["cli"], "instalar_comando");
    let pergunta = Pergunta {
        titulo: &titulo,
        texto: "O Clippit baixa o instalador oficial e roda o comando abaixo, como você: sem senha de \
                administrador e sem mexer fora da sua pasta pessoal. Depois você entra na conta pelo \
                navegador.",
        comando,
        botao_ok: "Instalar",
        perigoso: false,
    };
    let (exp, ctx, id) = (
        exp.clone(),
        ctx.clone(),
        p["id"].as_str().unwrap_or("").to_string(),
    );
    confirmar(origem, &pergunta, move || {
        comecar(&exp, &ctx, &id, Servico::Instalar)
    });
}

/// Roda `--provedor-instalar` ou `--provedor-entrar` e leva cada linha que ele imprime para a tela.
fn comecar(exp: &adw::ExpanderRow, ctx: &Contexto, id: &str, servico: Servico) {
    ctx.memoria.definir_tarefa(id, Tarefa::comecar(servico));
    ctx.memoria.redesenhar(id);
    exp.set_expanded(true); // o andamento aparece nas linhas de dentro
    let comando = match servico {
        Servico::Instalar => "--provedor-instalar",
        Servico::Entrar => "--provedor-entrar",
    };
    let (memoria, atualizar, linha_id) =
        (ctx.memoria.clone(), ctx.atualizar.clone(), id.to_string());
    let (memoria_fim, fim_id) = (ctx.memoria.clone(), id.to_string());
    stream(
        &[comando, id],
        move |linha| {
            let evento = parse_json_resposta(linha);
            let antes = memoria.tarefa(&linha_id).map(|t| t.estado);
            let depois = memoria.mexer_na_tarefa(&linha_id, |t| t.receber(&evento));
            memoria.redesenhar(&linha_id);
            // Deu certo: a lista lê o estado de verdade (programa instalado, conta conectada).
            if antes == Some(Estado::Rodando) && depois == Some(Estado::Concluida) {
                atualizar();
            }
        },
        move |_| {
            // Terminou sem "ok" nem "erro" (travou ou foi encerrado): a linha explica em vez de ficar parada.
            memoria_fim.mexer_na_tarefa(&fim_id, |t| t.interrompida());
            memoria_fim.redesenhar(&fim_id);
        },
    );
}
