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
use crate::ui::kit::estados::{aviso_com_acao, linha_carregando};
use crate::ui::kit::linhas::{botao, Estilo};
use crate::ui::kit::Pagina;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const RECARREGAR_DEPOIS_DE: Duration = Duration::from_secs(3);

type CarregarDados = Rc<dyn Fn(Rc<dyn Fn(Value)>)>;

fn grupo_nuvem_do(uso_row: &adw::ActionRow) -> adw::PreferencesGroup {
    uso_row
        .ancestor(adw::PreferencesGroup::static_type())
        .and_then(|g| g.downcast::<adw::PreferencesGroup>().ok())
        .expect("grupo Nuvem")
}

#[allow(clippy::too_many_arguments)]
fn aplicar_dados(
    dados: &Value,
    grupos: &Grupos,
    uso_row: &adw::ActionRow,
    linha_erro: &Rc<RefCell<Option<adw::ActionRow>>>,
    btn_uso_tentar: &Rc<RefCell<Option<gtk::Button>>>,
    memoria: &Rc<Memoria>,
    refresh_slot: &SlotAtualizar,
    dados_pagina: &Rc<RefCell<Value>>,
    revelar_servico: &Rc<dyn Fn(bool)>,
    projetos_dados_mudaram: &Rc<dyn Fn()>,
    refresh: AtualizarLista,
) {
    grupos.limpar();
    let grupo_nuvem = grupo_nuvem_do(uso_row);
    let indisponivel = dados.is_null();

    if let Some(r) = linha_erro.borrow_mut().take() {
        grupo_nuvem.remove(&r);
    }
    if let Some(b) = btn_uso_tentar.borrow_mut().take() {
        uso_row.remove(&b);
        uso_row.set_activatable_widget(None::<&gtk::Button>);
    }

    if indisponivel {
        eprintln!("❌ --provedores não respondeu ou devolveu JSON inválido");
        uso_row.set_visible(true);
        uso_row.set_title(&t!("dash.nuvem.uso_titulo"));
        uso_row.set_subtitle(&t!("dash.nuvem.uso_indisponivel"));
        revelar_servico(true);
        grupos.mostrar_os_que_tem_linhas();
        return;
    }

    revelar_servico(false);
    uso_row.set_visible(true);
    *dados_pagina.borrow_mut() = dados.clone();
    projetos_dados_mudaram();

    if dados["uso_hoje"].is_null() {
        uso_row.set_subtitle(&t!("dash.nuvem.uso_erro"));
        let btn = botao(&t!("dash.nuvem.tentar_de_novo"), Estilo::Normal);
        btn.connect_clicked({
            let refresh = refresh.clone();
            move |_| refresh()
        });
        uso_row.add_suffix(&btn);
        uso_row.set_activatable_widget(Some(&btn));
        *btn_uso_tentar.borrow_mut() = Some(btn);
    } else {
        uso_row.set_subtitle(&format_uso_hoje(&dados["uso_hoje"]));
    }

    if let Some(atualizar) = refresh_slot.borrow().clone() {
        let ctx = Contexto {
            atualizar,
            memoria: memoria.clone(),
            keyring: dados["keyring"].as_bool() != Some(false),
        };
        preencher(grupos, dados, &ctx);
    }
    grupos.mostrar_os_que_tem_linhas();
}

pub(crate) struct OpcoesMontagem {
    pub carregar: CarregarDados,
    pub atualizar_ao_abrir: bool,
}

pub fn create_page() -> gtk::Widget {
    montar_pagina(OpcoesMontagem {
        carregar: Rc::new(|ao_pronto| {
            run_async(&["--provedores"], move |out| {
                ao_pronto(parse_json_resposta(&out))
            });
        }),
        atualizar_ao_abrir: true,
    })
}

pub(crate) fn montar_pagina(opcoes: OpcoesMontagem) -> gtk::Widget {
    let memoria = Memoria::nova();
    let grupos = Grupos::novo();

    let nuvem_ligada = Rc::new(Cell::new(conf::get_bool("nuvem", false)));
    let faixa_servico = Rc::new(RefCell::new(None::<adw::Banner>));
    let dependentes: Rc<RefCell<Vec<gtk::Widget>>> = Rc::new(RefCell::new(Vec::new()));
    let em_uso = super::em_uso::construir();

    let aplicar_nuvem = {
        let dependentes = dependentes.clone();
        let nuvem_ligada = nuvem_ligada.clone();
        let atualizar_em_uso = em_uso.atualizar.clone();
        Rc::new(move |ligada: bool| {
            nuvem_ligada.set(ligada);
            for w in dependentes.borrow().iter() {
                w.set_sensitive(ligada);
            }
            atualizar_em_uso(ligada);
        })
    };

    let mut pagina = Pagina::nova();

    let refresh_slot: SlotAtualizar = Rc::new(RefCell::new(None));
    let refresh_para_faixa: SlotAtualizar = Rc::new(RefCell::new(None));
    let refresh_self: SlotAtualizar = Rc::new(RefCell::new(None));
    let ultima_carga = Rc::new(Cell::new(Instant::now()));

    let revelar_servico: Rc<dyn Fn(bool)> = {
        let faixa_servico = faixa_servico.clone();
        Rc::new(move |mostrar: bool| {
            if let Some(b) = faixa_servico.borrow().as_ref() {
                b.set_revealed(mostrar);
            }
        })
    };

    let faixa_indisponivel = aviso_com_acao(
        &t!("dash.nuvem.servico_indisponivel"),
        &t!("dash.nuvem.tentar_de_novo"),
        {
            let refresh_para_faixa = refresh_para_faixa.clone();
            move || {
                if let Some(r) = refresh_para_faixa.borrow().clone() {
                    r();
                }
            }
        },
    );
    faixa_indisponivel.set_revealed(false);
    *faixa_servico.borrow_mut() = Some(faixa_indisponivel.clone());
    pagina = pagina.com(&faixa_indisponivel);

    let nuvem = nuvem::construir({
        let aplicar = aplicar_nuvem.clone();
        Rc::new(move |ligada| aplicar(ligada))
    });
    let uso_row = nuvem.uso.clone();
    let linha_erro: Rc<RefCell<Option<adw::ActionRow>>> = Rc::new(RefCell::new(None));
    let btn_uso_tentar: Rc<RefCell<Option<gtk::Button>>> = Rc::new(RefCell::new(None));
    pagina = pagina.com(&nuvem.grupo).com(&em_uso.grupo);

    let dados_pagina: Rc<RefCell<Value>> = Rc::new(RefCell::new(Value::Null));
    let projetos = super::projetos::construir(dados_pagina.clone());
    dependentes
        .borrow_mut()
        .push(projetos.grupo.clone().upcast());
    let projetos_dados_mudaram = projetos.dados_mudaram.clone();

    let carregar = opcoes.carregar.clone();
    let atualizar_para_conta: CarregarDados = {
        let dados_pagina = dados_pagina.clone();
        let projetos_dados_mudaram = projetos_dados_mudaram.clone();
        let carregar = carregar.clone();
        Rc::new(move |ao_pronto| {
            carregar(Rc::new({
                let dados_pagina = dados_pagina.clone();
                let projetos_dados_mudaram = projetos_dados_mudaram.clone();
                let ao_pronto = ao_pronto.clone();
                move |dados| {
                    *dados_pagina.borrow_mut() = dados.clone();
                    projetos_dados_mudaram();
                    ao_pronto(dados);
                }
            }));
        })
    };

    let contas = super::conta::construir(atualizar_para_conta);
    dependentes.borrow_mut().push(contas.clone().upcast());

    let carregando = linha_carregando(&t!("dash.nuvem.carregando"));
    grupos.do_grupo(Grupo::ChavesDeApi).adicionar(&carregando);
    grupos.mostrar_os_que_tem_linhas();

    let refresh: AtualizarLista = {
        let (
            grupos,
            uso_row,
            linha_erro,
            btn_uso_tentar,
            memoria,
            refresh_slot,
            dados_pagina,
            revelar_servico,
            refresh_self,
            carregar,
            ultima_carga,
        ) = (
            grupos.clone(),
            uso_row.clone(),
            linha_erro.clone(),
            btn_uso_tentar.clone(),
            memoria.clone(),
            refresh_slot.clone(),
            dados_pagina.clone(),
            revelar_servico.clone(),
            refresh_self.clone(),
            carregar.clone(),
            ultima_carga.clone(),
        );
        let projetos_dados_mudaram = projetos_dados_mudaram.clone();
        Rc::new(move || {
            ultima_carga.set(Instant::now());
            carregar(Rc::new({
                let (
                    grupos,
                    uso_row,
                    linha_erro,
                    btn_uso_tentar,
                    memoria,
                    refresh_slot,
                    dados_pagina,
                    revelar_servico,
                    refresh_self,
                    projetos_dados_mudaram,
                ) = (
                    grupos.clone(),
                    uso_row.clone(),
                    linha_erro.clone(),
                    btn_uso_tentar.clone(),
                    memoria.clone(),
                    refresh_slot.clone(),
                    dados_pagina.clone(),
                    revelar_servico.clone(),
                    refresh_self.clone(),
                    projetos_dados_mudaram.clone(),
                );
                move |dados| {
                    let refresh = refresh_self
                        .borrow()
                        .clone()
                        .expect("refresh ainda não foi ligado");
                    aplicar_dados(
                        &dados,
                        &grupos,
                        &uso_row,
                        &linha_erro,
                        &btn_uso_tentar,
                        &memoria,
                        &refresh_slot,
                        &dados_pagina,
                        &revelar_servico,
                        &projetos_dados_mudaram,
                        refresh,
                    );
                }
            }));
        })
    };
    *refresh_slot.borrow_mut() = Some(refresh.clone());
    *refresh_para_faixa.borrow_mut() = Some(refresh.clone());
    *refresh_self.borrow_mut() = Some(refresh.clone());

    let botao_add = formulario::botao_adicionar(refresh.clone());
    grupos
        .botao_chaves_cabecalho()
        .set_header_suffix(Some(&botao_add));

    // Primeiro o que a pessoa vem fazer (conectar uma assinatura ou uma chave); o uso das contas e os projetos, que
    // são ajuste fino, ficam no fim.
    for g in grupos.para_a_pagina() {
        pagina = pagina.com(g);
        dependentes.borrow_mut().push(g.clone().upcast());
    }
    pagina = pagina.com(&contas).com(&projetos.grupo);

    let widget = pagina.construir();

    aplicar_nuvem(nuvem_ligada.get());

    if opcoes.atualizar_ao_abrir {
        refresh();
        let refresh_ao_abrir = refresh.clone();
        let widget_clone = widget.clone();
        widget_clone.connect_map(move |_| {
            if ultima_carga.get().elapsed() > RECARREGAR_DEPOIS_DE {
                refresh_ao_abrir();
            }
        });
    }

    widget
}

#[cfg(test)]
pub(crate) fn montar_pagina_fixture(dados: Value, nuvem_ligada: bool) -> gtk::Widget {
    if nuvem_ligada {
        crate::ui::kit::ajustes::salvar_conf("nuvem", "true");
    } else {
        crate::ui::kit::ajustes::salvar_conf("nuvem", "false");
    }
    let dados = Rc::new(dados);
    montar_pagina(OpcoesMontagem {
        carregar: Rc::new(move |ao_pronto| ao_pronto((*dados).clone())),
        atualizar_ao_abrir: true,
    })
}
