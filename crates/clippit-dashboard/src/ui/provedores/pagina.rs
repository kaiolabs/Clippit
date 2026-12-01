//! Monta a página "Nuvem e assinaturas" e refaz a lista de provedores quando algo muda.

use super::apresentacao::Grupo;
use super::formulario;
use super::grupo::Grupos;
use super::lista::preencher;
use super::memoria::Memoria;
use super::nuvem;
use super::{AtualizarLista, Contexto, SlotAtualizar};
use crate::ui::backend::run_async;
use crate::ui::conf;
use crate::ui::ia_ref::{format_uso_hoje, parse_json_resposta};
use crate::ui::kit::estados::{aviso, aviso_com_acao, linha_carregando};
use crate::ui::kit::Pagina;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const RECARREGAR_DEPOIS_DE: Duration = Duration::from_secs(3);

pub fn create_page() -> gtk::Widget {
    let memoria = Memoria::nova();
    let grupos = Grupos::novo();

    let nuvem_ligada = Rc::new(Cell::new(conf::get_bool("nuvem", false)));
    let faixa_off = Rc::new(RefCell::new(None::<adw::Banner>));
    let faixa_servico = Rc::new(RefCell::new(None::<adw::Banner>));

    let dependentes: Rc<RefCell<Vec<gtk::Widget>>> = Rc::new(RefCell::new(Vec::new()));

    let aplicar_nuvem = {
        let dependentes = dependentes.clone();
        let faixa_off = faixa_off.clone();
        let nuvem_ligada = nuvem_ligada.clone();
        Rc::new(move |ligada: bool| {
            nuvem_ligada.set(ligada);
            for w in dependentes.borrow().iter() {
                w.set_sensitive(ligada);
            }
            if let Some(b) = faixa_off.borrow().as_ref() {
                b.set_revealed(!ligada);
            }
        })
    };

    let mut pagina = Pagina::nova();
    let aviso_banner = aviso(&t!("dash.nuvem.aviso_desligada"));
    aviso_banner.set_revealed(!nuvem_ligada.get());
    *faixa_off.borrow_mut() = Some(aviso_banner.clone());
    pagina = pagina.com(&aviso_banner);

    let nuvem = nuvem::construir({
        let aplicar = aplicar_nuvem.clone();
        Rc::new(move |ligada| aplicar(ligada))
    });
    let uso_row = nuvem.uso.clone();
    pagina = pagina.com(&nuvem.grupo);

    let dados_pagina: Rc<RefCell<serde_json::Value>> =
        Rc::new(RefCell::new(serde_json::Value::Null));
    let projetos = super::projetos::construir(dados_pagina.clone());
    pagina = pagina.com(&projetos.grupo);
    dependentes
        .borrow_mut()
        .push(projetos.grupo.clone().upcast());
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

    let contas = super::conta::construir(atualizar_para_conta);
    pagina = pagina.com(&contas);
    dependentes.borrow_mut().push(contas.clone().upcast());

    let carregando = linha_carregando(&t!("dash.nuvem.carregando"));
    grupos.do_grupo(Grupo::ChavesDeApi).adicionar(&carregando);
    grupos.mostrar_os_que_tem_linhas();

    let refresh_slot: SlotAtualizar = Rc::new(RefCell::new(None));
    let ultima_carga = Rc::new(Cell::new(Instant::now()));

    let revelar_servico = {
        let faixa_servico = faixa_servico.clone();
        Rc::new(move |mostrar: bool| {
            if let Some(b) = faixa_servico.borrow().as_ref() {
                b.set_revealed(mostrar);
            }
        })
    };

    let refresh: AtualizarLista = {
        let (grupos, uso_row, memoria, refresh_slot, ultima_carga, dados_pagina, revelar_servico) = (
            grupos.clone(),
            uso_row.clone(),
            memoria.clone(),
            refresh_slot.clone(),
            ultima_carga.clone(),
            dados_pagina.clone(),
            revelar_servico.clone(),
        );
        let projetos_dados_mudaram = projetos_dados_mudaram.clone();
        Rc::new(move || {
            ultima_carga.set(Instant::now());
            run_async(&["--provedores"], {
                let (grupos, uso_row, memoria, refresh_slot, dados_pagina, revelar_servico) = (
                    grupos.clone(),
                    uso_row.clone(),
                    memoria.clone(),
                    refresh_slot.clone(),
                    dados_pagina.clone(),
                    revelar_servico.clone(),
                );
                let projetos_dados_mudaram = projetos_dados_mudaram.clone();
                move |out| {
                    let dados = parse_json_resposta(&out);
                    grupos.limpar();
                    let indisponivel = dados.is_null();
                    if indisponivel {
                        eprintln!("❌ --provedores não respondeu ou devolveu JSON inválido");
                        uso_row.set_subtitle(&t!("dash.nuvem.uso_erro"));
                        revelar_servico(true);
                    } else {
                        revelar_servico(false);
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
                    if indisponivel || grupos.vazio() {
                        revelar_servico(true);
                    }
                    grupos.mostrar_os_que_tem_linhas();
                }
            });
        })
    };
    *refresh_slot.borrow_mut() = Some(refresh.clone());

    let botao_add = formulario::botao_adicionar(refresh.clone());
    grupos
        .botao_chaves_cabecalho()
        .set_header_suffix(Some(&botao_add));

    for g in grupos.para_a_pagina() {
        pagina = pagina.com(g);
        dependentes.borrow_mut().push(g.clone().upcast());
    }

    let refresh_servico = refresh.clone();
    let faixa_indisponivel = aviso_com_acao(
        &t!("dash.nuvem.servico_indisponivel"),
        &t!("dash.nuvem.tentar_de_novo"),
        move || refresh_servico(),
    );
    faixa_indisponivel.set_revealed(false);
    *faixa_servico.borrow_mut() = Some(faixa_indisponivel.clone());
    pagina = pagina.com(&faixa_indisponivel);

    let widget = pagina.construir();

    aplicar_nuvem(nuvem_ligada.get());

    refresh();

    let refresh_ao_abrir = refresh.clone();
    let widget_clone = widget.clone();
    widget_clone.connect_map(move |_| {
        if ultima_carga.get().elapsed() > RECARREGAR_DEPOIS_DE {
            refresh_ao_abrir();
        }
    });

    widget
}
