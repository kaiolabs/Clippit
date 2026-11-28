//! Monta a página "Provedores de IA" e refaz a lista de provedores quando algo muda.

use super::apresentacao::Grupo;
use super::formulario;
use super::grupo::Grupos;
use super::lista::preencher;
use super::memoria::Memoria;
use super::nuvem;
use super::{AtualizarLista, Contexto, SlotAtualizar, SEM_RESPOSTA};
use crate::ui::backend::run_async;
use crate::ui::ia_ref::{format_uso_hoje, parse_json_resposta};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Quanto tempo uma lista carregada vale ao abrir a página de novo.
const RECARREGAR_DEPOIS_DE: Duration = Duration::from_secs(3);

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    let memoria = Memoria::nova();
    let grupos = Grupos::novo();
    let carregando = adw::ActionRow::new();
    carregando.set_title("Carregando…");
    grupos.do_grupo(Grupo::ChavesDeApi).adicionar(&carregando);
    grupos.mostrar_os_que_tem_linhas();

    let nuvem = nuvem::construir();
    let uso_row = nuvem.uso.clone();
    page.add(&nuvem.grupo);

    let dados_pagina: Rc<RefCell<serde_json::Value>> =
        Rc::new(RefCell::new(serde_json::Value::Null));
    let projetos = super::projetos::construir(dados_pagina.clone());
    page.add(&projetos.grupo);
    let projetos_dados_mudaram = projetos.dados_mudaram.clone();

    type AtualizarProvedoresCb = Rc<dyn Fn(Rc<dyn Fn(serde_json::Value)>)>;
    let atualizar_para_conta: AtualizarProvedoresCb = {
        let dados_pagina = dados_pagina.clone();
        let projetos_dados_mudaram = projetos_dados_mudaram.clone();
        Rc::new(move |ao_pronto| {
            run_async(&["--provedores"], {
                let dados_pagina = dados_pagina.clone();
                let ao_pronto = ao_pronto.clone();
                let projetos_dados_mudaram = projetos_dados_mudaram.clone();
                move |out| {
                    let dados = parse_json_resposta(&out);
                    *dados_pagina.borrow_mut() = dados.clone();
                    projetos_dados_mudaram();
                    ao_pronto(dados);
                }
            });
        })
    };
    page.add(&super::conta::construir(atualizar_para_conta));
    for grupo in grupos.para_a_pagina() {
        page.add(grupo);
    }

    let refresh_slot: SlotAtualizar = Rc::new(RefCell::new(None));
    let ultima_carga = Rc::new(Cell::new(Instant::now()));
    let refresh: AtualizarLista = {
        let (grupos, uso_row, memoria, refresh_slot, ultima_carga, dados_pagina) = (
            grupos.clone(),
            uso_row.clone(),
            memoria.clone(),
            refresh_slot.clone(),
            ultima_carga.clone(),
            dados_pagina.clone(),
        );
        let projetos_dados_mudaram = projetos_dados_mudaram.clone();
        Rc::new(move || {
            ultima_carga.set(Instant::now());
            run_async(&["--provedores"], {
                let (grupos, uso_row, memoria, refresh_slot, dados_pagina) = (
                    grupos.clone(),
                    uso_row.clone(),
                    memoria.clone(),
                    refresh_slot.clone(),
                    dados_pagina.clone(),
                );
                let projetos_dados_mudaram = projetos_dados_mudaram.clone();
                move |out| {
                    let dados = parse_json_resposta(&out);
                    grupos.limpar();
                    if dados.is_null() {
                        uso_row.set_subtitle("Não consegui carregar o uso");
                    } else {
                        *dados_pagina.borrow_mut() = dados.clone();
                        projetos_dados_mudaram();
                        uso_row.set_subtitle(&format_uso_hoje(&dados["uso_hoje"]));
                        if let Some(atualizar) = refresh_slot.borrow().clone() {
                            let ctx = Contexto {
                                atualizar,
                                memoria: memoria.clone(),
                                keyring: dados["keyring"].as_bool() != Some(false),
                            };
                            preencher(&grupos, &dados, &ctx);
                        }
                    }
                    if grupos.vazio() {
                        let erro = adw::ActionRow::new();
                        erro.set_title("Serviço indisponível");
                        erro.set_subtitle(SEM_RESPOSTA);
                        grupos.do_grupo(Grupo::ChavesDeApi).adicionar(&erro);
                    }
                    grupos.mostrar_os_que_tem_linhas();
                }
            });
        })
    };
    *refresh_slot.borrow_mut() = Some(refresh.clone());

    page.add(&formulario::construir(refresh.clone()));

    // Primeira carga da lista.
    refresh();

    // Abrir a página de novo também atualiza: dá para instalar o Codex num terminal e ver o painel notar.
    // Quem troca de aba e volta logo em seguida não precisa de uma carga nova.
    let refresh_ao_abrir = refresh.clone();
    page.connect_map(move |_| {
        if ultima_carga.get().elapsed() > RECARREGAR_DEPOIS_DE {
            refresh_ao_abrir();
        }
    });

    page.upcast()
}
