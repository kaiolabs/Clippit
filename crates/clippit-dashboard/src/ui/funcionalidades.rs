//! Funcionalidades: tudo o que o Clippit faz, como funciona e como usar.
//! Cada item abre para mostrar os passos e as teclas. Tem busca no topo.

use super::style;
use crate::ui::kit::estados::estado_vazio;
use crate::ui::kit::linhas::{botao, grupo, Estilo};
use crate::ui::kit::{nav, Destino, Pagina};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

struct Funcionalidade {
    titulo: String,
    resumo: String,
    teclas: Vec<String>,
    passos: Vec<String>,
    abrir: Option<Destino>,
}

struct Grupo {
    titulo: String,
    itens: Vec<Funcionalidade>,
}

macro_rules! passos {
    ($($chave:literal),+ $(,)?) => {
        vec![$(t!($chave).into_owned()),+]
    };
}

fn rotulo_abrir(destino: Destino) -> String {
    match destino {
        Destino::Geral => t!("dash.guia.abrir_geral"),
        Destino::Lancador => t!("dash.guia.abrir_lancador"),
        Destino::Atalhos => t!("dash.guia.abrir_atalhos"),
        Destino::AtalhosFixas => t!("dash.guia.abrir_teclas_fixas"),
        Destino::Privacidade => t!("dash.guia.abrir_privacidade"),
        Destino::PrivacidadeRegras => t!("dash.guia.abrir_regras"),
        Destino::PrivacidadeCofre => t!("dash.guia.abrir_cofre"),
        Destino::Escrita => t!("dash.guia.abrir_escrita"),
        Destino::Ia => t!("dash.guia.abrir_ia"),
        Destino::IaModelos => t!("dash.guia.abrir_modelos"),
        Destino::IaNuvem => t!("dash.guia.abrir_nuvem"),
        Destino::IaAgentes => t!("dash.guia.abrir_agentes"),
        Destino::IaAssistente => t!("dash.guia.abrir_assistente"),
        Destino::IaDocumentos => t!("dash.guia.abrir_documentos"),
        Destino::EscritaDesempenho => t!("dash.guia.abrir_desempenho"),
        _ => t!("dash.guia.abrir_geral"),
    }
    .into_owned()
}

fn grupos() -> Vec<Grupo> {
    vec![
        Grupo {
            titulo: t!("dash.guia.grupo_lancador").into_owned(),
            itens: vec![
                Funcionalidade {
                    titulo: t!("dash.guia.lancador_titulo").into_owned(),
                    resumo: t!("dash.guia.lancador_resumo").into_owned(),
                    teclas: vec!["{lancador}".into()],
                    passos: passos![
                        "dash.guia.lancador_passo1",
                        "dash.guia.lancador_passo2",
                        "dash.guia.lancador_passo3",
                        "dash.guia.lancador_passo4",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.teclas_titulo").into_owned(),
                    resumo: t!("dash.guia.teclas_resumo").into_owned(),
                    teclas: vec![":".into(), ";".into(), ">".into(), "?".into()],
                    passos: passos![
                        "dash.guia.teclas_passo1",
                        "dash.guia.teclas_passo2",
                        "dash.guia.teclas_passo3",
                        "dash.guia.teclas_passo4",
                    ],
                    abrir: Some(Destino::AtalhosFixas),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.contas_titulo").into_owned(),
                    resumo: t!("dash.guia.contas_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.contas_passo1",
                        "dash.guia.contas_passo2",
                        "dash.guia.contas_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.controles_titulo").into_owned(),
                    resumo: t!("dash.guia.controles_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.controles_passo1",
                        "dash.guia.controles_passo2",
                        "dash.guia.controles_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.emoji_titulo").into_owned(),
                    resumo: t!("dash.guia.emoji_resumo").into_owned(),
                    teclas: vec!["{emoji}".into(), ":".into()],
                    passos: passos![
                        "dash.guia.emoji_passo1",
                        "dash.guia.emoji_passo2",
                        "dash.guia.emoji_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.snippets_titulo").into_owned(),
                    resumo: t!("dash.guia.snippets_resumo").into_owned(),
                    teclas: vec!["{snippets}".into(), ";".into()],
                    passos: passos![
                        "dash.guia.snippets_passo1",
                        "dash.guia.snippets_passo2",
                        "dash.guia.snippets_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.devtools_titulo").into_owned(),
                    resumo: t!("dash.guia.devtools_resumo").into_owned(),
                    teclas: vec![">".into()],
                    passos: passos![
                        "dash.guia.devtools_passo1",
                        "dash.guia.devtools_passo2",
                        "dash.guia.devtools_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.navegador_titulo").into_owned(),
                    resumo: t!("dash.guia.navegador_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.navegador_passo1",
                        "dash.guia.navegador_passo2",
                        "dash.guia.navegador_passo3",
                    ],
                    abrir: Some(Destino::Lancador),
                },
            ],
        },
        Grupo {
            titulo: t!("dash.guia.grupo_historico").into_owned(),
            itens: vec![
                Funcionalidade {
                    titulo: t!("dash.guia.historico_titulo").into_owned(),
                    resumo: t!("dash.guia.historico_resumo").into_owned(),
                    teclas: vec!["{historico}".into()],
                    passos: passos![
                        "dash.guia.historico_passo1",
                        "dash.guia.historico_passo2",
                        "dash.guia.historico_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.transformar_titulo").into_owned(),
                    resumo: t!("dash.guia.transformar_resumo").into_owned(),
                    teclas: vec!["{transformar}".into()],
                    passos: passos![
                        "dash.guia.transformar_passo1",
                        "dash.guia.transformar_passo2",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.historico_rico_titulo").into_owned(),
                    resumo: t!("dash.guia.historico_rico_resumo").into_owned(),
                    teclas: vec!["{menu_acoes}".into()],
                    passos: passos![
                        "dash.guia.historico_rico_passo1",
                        "dash.guia.historico_rico_passo2",
                        "dash.guia.historico_rico_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.regras_titulo").into_owned(),
                    resumo: t!("dash.guia.regras_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.regras_passo1",
                        "dash.guia.regras_passo2",
                        "dash.guia.regras_passo3",
                        "dash.guia.regras_passo4",
                    ],
                    abrir: Some(Destino::PrivacidadeRegras),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.protecao_titulo").into_owned(),
                    resumo: t!("dash.guia.protecao_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.protecao_passo1",
                        "dash.guia.protecao_passo2",
                        "dash.guia.protecao_passo3",
                        "dash.guia.protecao_passo4",
                        "dash.guia.protecao_passo5",
                    ],
                    abrir: Some(Destino::Privacidade),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.cofre_titulo").into_owned(),
                    resumo: t!("dash.guia.cofre_resumo").into_owned(),
                    teclas: vec!["{cofre}".into()],
                    passos: passos![
                        "dash.guia.cofre_passo1",
                        "dash.guia.cofre_passo2",
                        "dash.guia.cofre_passo3",
                        "dash.guia.cofre_passo4",
                    ],
                    abrir: Some(Destino::PrivacidadeCofre),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.fila_titulo").into_owned(),
                    resumo: t!("dash.guia.fila_resumo").into_owned(),
                    teclas: vec![
                        "{fila_modo}".into(),
                        "{fila_proximo}".into(),
                        "{fila_adicionar}".into(),
                    ],
                    passos: passos![
                        "dash.guia.fila_passo1",
                        "dash.guia.fila_passo2",
                        "dash.guia.fila_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.busca_sig_titulo").into_owned(),
                    resumo: t!("dash.guia.busca_sig_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos!["dash.guia.busca_sig_passo1", "dash.guia.busca_sig_passo2",],
                    abrir: Some(Destino::IaDocumentos),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.prints_titulo").into_owned(),
                    resumo: t!("dash.guia.prints_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.prints_passo1",
                        "dash.guia.prints_passo2",
                        "dash.guia.prints_passo3",
                    ],
                    abrir: Some(Destino::Geral),
                },
            ],
        },
        Grupo {
            titulo: t!("dash.guia.grupo_tela").into_owned(),
            itens: vec![
                Funcionalidade {
                    titulo: t!("dash.guia.captura_titulo").into_owned(),
                    resumo: t!("dash.guia.captura_resumo").into_owned(),
                    teclas: vec!["{captura}".into()],
                    passos: passos![
                        "dash.guia.captura_passo1",
                        "dash.guia.captura_passo2",
                        "dash.guia.captura_passo3",
                        "dash.guia.captura_passo4",
                        "dash.guia.captura_passo5",
                        "dash.guia.captura_passo6",
                        "dash.guia.captura_passo7",
                    ],
                    abrir: Some(Destino::Geral),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.ocr_regiao_titulo").into_owned(),
                    resumo: t!("dash.guia.ocr_regiao_resumo").into_owned(),
                    teclas: vec!["{ocr_regiao}".into()],
                    passos: passos![
                        "dash.guia.ocr_regiao_passo1",
                        "dash.guia.ocr_regiao_passo2",
                        "dash.guia.ocr_regiao_passo3",
                        "dash.guia.ocr_regiao_passo4",
                    ],
                    abrir: Some(Destino::Geral),
                },
            ],
        },
        Grupo {
            titulo: t!("dash.guia.grupo_ia").into_owned(),
            itens: vec![
                Funcionalidade {
                    titulo: t!("dash.guia.chat_ia_titulo").into_owned(),
                    resumo: t!("dash.guia.chat_ia_resumo").into_owned(),
                    teclas: vec!["{ia}".into()],
                    passos: passos![
                        "dash.guia.chat_ia_passo1",
                        "dash.guia.chat_ia_passo2",
                        "dash.guia.chat_ia_passo3",
                        "dash.guia.chat_ia_passo4",
                        "dash.guia.chat_ia_passo5",
                    ],
                    abrir: Some(Destino::Ia),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.capacidades_titulo").into_owned(),
                    resumo: t!("dash.guia.capacidades_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.capacidades_passo1",
                        "dash.guia.capacidades_passo2",
                        "dash.guia.capacidades_passo3",
                        "dash.guia.capacidades_passo4",
                        "dash.guia.capacidades_passo5",
                        "dash.guia.capacidades_passo6",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.comandos_titulo").into_owned(),
                    resumo: t!("dash.guia.comandos_resumo").into_owned(),
                    teclas: vec!["Enter".into()],
                    passos: passos![
                        "dash.guia.comandos_passo1",
                        "dash.guia.comandos_passo2",
                        "dash.guia.comandos_passo3",
                        "dash.guia.comandos_passo4",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.segundo_plano_titulo").into_owned(),
                    resumo: t!("dash.guia.segundo_plano_resumo").into_owned(),
                    teclas: vec!["{fechar}".into(), "{parar}".into()],
                    passos: passos![
                        "dash.guia.segundo_plano_passo1",
                        "dash.guia.segundo_plano_passo2",
                        "dash.guia.segundo_plano_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.atividade_titulo").into_owned(),
                    resumo: t!("dash.guia.atividade_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.atividade_passo1",
                        "dash.guia.atividade_passo2",
                        "dash.guia.atividade_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.acoes_texto_titulo").into_owned(),
                    resumo: t!("dash.guia.acoes_texto_resumo").into_owned(),
                    teclas: vec!["{acoes}".into()],
                    passos: passos![
                        "dash.guia.acoes_texto_passo1",
                        "dash.guia.acoes_texto_passo2",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.ditado_titulo").into_owned(),
                    resumo: t!("dash.guia.ditado_resumo").into_owned(),
                    teclas: vec!["{ditado}".into()],
                    passos: passos!["dash.guia.ditado_passo1"],
                    abrir: Some(Destino::Escrita),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.ditado_global_titulo").into_owned(),
                    resumo: t!("dash.guia.ditado_global_resumo").into_owned(),
                    teclas: vec!["{ditado_global}".into()],
                    passos: passos![
                        "dash.guia.ditado_global_passo1",
                        "dash.guia.ditado_global_passo2",
                        "dash.guia.ditado_global_passo3",
                    ],
                    abrir: Some(Destino::Atalhos),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.perguntar_docs_titulo").into_owned(),
                    resumo: t!("dash.guia.perguntar_docs_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.perguntar_docs_passo1",
                        "dash.guia.perguntar_docs_passo2",
                        "dash.guia.perguntar_docs_passo3",
                    ],
                    abrir: Some(Destino::IaDocumentos),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.modelo_funcao_titulo").into_owned(),
                    resumo: t!("dash.guia.modelo_funcao_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.modelo_funcao_passo1",
                        "dash.guia.modelo_funcao_passo2",
                        "dash.guia.modelo_funcao_passo3",
                        "dash.guia.modelo_funcao_passo4",
                    ],
                    abrir: Some(Destino::Ia),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.modelos_locais_titulo").into_owned(),
                    resumo: t!("dash.guia.modelos_locais_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.modelos_locais_passo1",
                        "dash.guia.modelos_locais_passo2",
                        "dash.guia.modelos_locais_passo3",
                        "dash.guia.modelos_locais_passo4",
                    ],
                    abrir: Some(Destino::IaModelos),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.nuvem_titulo").into_owned(),
                    resumo: t!("dash.guia.nuvem_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.nuvem_passo1",
                        "dash.guia.nuvem_passo2",
                        "dash.guia.nuvem_passo3",
                        "dash.guia.nuvem_passo4",
                        "dash.guia.nuvem_passo5",
                    ],
                    abrir: Some(Destino::IaNuvem),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.mcp_titulo").into_owned(),
                    resumo: t!("dash.guia.mcp_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.mcp_passo1",
                        "dash.guia.mcp_passo2",
                        "dash.guia.mcp_passo3",
                        "dash.guia.mcp_passo4",
                    ],
                    abrir: Some(Destino::IaAgentes),
                },
            ],
        },
        Grupo {
            titulo: t!("dash.guia.grupo_escrita").into_owned(),
            itens: vec![
                Funcionalidade {
                    titulo: t!("dash.guia.corretor_titulo").into_owned(),
                    resumo: t!("dash.guia.corretor_resumo").into_owned(),
                    teclas: vec!["{sugestoes}".into(), "{aplicar}".into()],
                    passos: passos![
                        "dash.guia.corretor_passo1",
                        "dash.guia.corretor_passo2",
                        "dash.guia.corretor_passo3",
                        "dash.guia.corretor_passo4",
                        "dash.guia.corretor_passo5",
                        "dash.guia.corretor_passo6",
                    ],
                    abrir: Some(Destino::Escrita),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.aprende_titulo").into_owned(),
                    resumo: t!("dash.guia.aprende_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.aprende_passo1",
                        "dash.guia.aprende_passo2",
                        "dash.guia.aprende_passo3",
                    ],
                    abrir: Some(Destino::IaAssistente),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.assistente_titulo").into_owned(),
                    resumo: t!("dash.guia.assistente_resumo").into_owned(),
                    teclas: vec!["{assistente}".into()],
                    passos: passos![
                        "dash.guia.assistente_passo1",
                        "dash.guia.assistente_passo2",
                        "dash.guia.assistente_passo3",
                    ],
                    abrir: Some(Destino::IaAssistente),
                },
            ],
        },
        Grupo {
            titulo: t!("dash.guia.grupo_sistema").into_owned(),
            itens: vec![
                Funcionalidade {
                    titulo: t!("dash.guia.modo_jogo_titulo").into_owned(),
                    resumo: t!("dash.guia.modo_jogo_resumo").into_owned(),
                    teclas: vec!["{modo_jogo}".into()],
                    passos: passos!["dash.guia.modo_jogo_passo1", "dash.guia.modo_jogo_passo2",],
                    abrir: Some(Destino::EscritaDesempenho),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.doutor_titulo").into_owned(),
                    resumo: t!("dash.guia.doutor_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.doutor_passo1",
                        "dash.guia.doutor_passo2",
                        "dash.guia.doutor_passo3",
                        "dash.guia.doutor_passo4",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.privacidade_titulo").into_owned(),
                    resumo: t!("dash.guia.privacidade_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.privacidade_passo1",
                        "dash.guia.privacidade_passo2",
                        "dash.guia.privacidade_passo3",
                        "dash.guia.privacidade_passo4",
                        "dash.guia.privacidade_passo5",
                    ],
                    abrir: Some(Destino::Privacidade),
                },
                Funcionalidade {
                    titulo: t!("dash.guia.indicador_titulo").into_owned(),
                    resumo: t!("dash.guia.indicador_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.indicador_passo1",
                        "dash.guia.indicador_passo2",
                        "dash.guia.indicador_passo3",
                    ],
                    abrir: None,
                },
                Funcionalidade {
                    titulo: t!("dash.guia.fora_gnome_titulo").into_owned(),
                    resumo: t!("dash.guia.fora_gnome_resumo").into_owned(),
                    teclas: Vec::new(),
                    passos: passos![
                        "dash.guia.fora_gnome_passo1",
                        "dash.guia.fora_gnome_passo2",
                        "dash.guia.fora_gnome_passo3",
                    ],
                    abrir: None,
                },
            ],
        },
    ]
}

/// Troca {ia}, {lancador}… pelo atalho que o usuário configurou (Atalhos).
fn resolve(texto: &str) -> String {
    let mut out = texto.to_string();
    if out.contains("{historico}") {
        out = out.replace("{historico}", &history_key());
    }
    for id in super::atalhos::ids() {
        let tag = format!("{{{id}}}");
        if out.contains(&tag) {
            out = out.replace(&tag, &super::atalhos::pretty(&super::atalhos::current(id)));
        }
    }
    out
}

/// O atalho do histórico vem do GNOME (config.toml), não do corretor.conf.
fn history_key() -> String {
    let cfg = clippit_core::Config::load().unwrap_or_default();
    let m = match cfg.hotkeys.show_history_modifier.to_lowercase().as_str() {
        "ctrl" | "control" => "Ctrl".to_string(),
        "super" | "meta" => "Super".into(),
        "shift" => "Shift".into(),
        "alt" => "Alt".into(),
        o => o.to_string(),
    };
    format!("{m}+{}", cfg.hotkeys.show_history_key.to_uppercase())
}

type Live = Rc<RefCell<Vec<(gtk::Label, String)>>>;

fn keycaps(keys: &[String], live: &Live) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    b.set_valign(gtk::Align::Center);
    for k in keys {
        let modelo = k.clone();
        let l = gtk::Label::new(Some(&resolve(k)));
        l.add_css_class("clip-key");
        live.borrow_mut().push((l.clone(), modelo));
        b.append(&l);
    }
    b
}

fn haystack(f: &Funcionalidade) -> String {
    let teclas = f.teclas.join(" ");
    let passos = f.passos.join(" ");
    format!("{} {} {} {}", f.titulo, f.resumo, teclas, passos).to_lowercase()
}

pub fn create_page() -> gtk::Widget {
    let live: Live = Rc::new(RefCell::new(Vec::new()));

    let busca_grupo = grupo("", None);
    let busca = gtk::SearchEntry::new();
    busca.set_placeholder_text(Some(&t!("dash.guia.busca_placeholder")));
    busca.add_css_class("clip-search");
    busca_grupo.add(&busca);

    let vazio = estado_vazio(
        "edit-find-symbolic",
        &t!("dash.guia.vazio_titulo"),
        Some(&t!("dash.guia.vazio_desc")),
    );
    vazio.set_visible(false);

    let mut pagina = Pagina::nova().com(&busca_grupo);
    let mut rows: Vec<(adw::ExpanderRow, String, usize)> = Vec::new();
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();

    for (gi, grupo_dados) in grupos().into_iter().enumerate() {
        let g = grupo(&grupo_dados.titulo, None);
        for f in grupo_dados.itens {
            let row = adw::ExpanderRow::new();
            row.set_title(&f.titulo);
            row.set_subtitle(&f.resumo);
            let right = keycaps(&f.teclas, &live);
            right.append(&style::seta_expansor(&row));
            row.add_suffix(&right);

            let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
            body.set_margin_start(14);
            body.set_margin_end(14);
            body.set_margin_top(8);
            body.set_margin_bottom(12);

            for (i, p) in f.passos.iter().enumerate() {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let n = gtk::Label::new(Some(&format!("{}", i + 1)));
                n.add_css_class("clip-step");
                n.set_valign(gtk::Align::Start);
                let modelo = p.clone();
                let texto = gtk::Label::new(Some(&resolve(p)));
                live.borrow_mut().push((texto.clone(), modelo));
                texto.set_wrap(true);
                texto.set_xalign(0.0);
                texto.set_hexpand(true);
                texto.add_css_class("clip-step-text");
                line.append(&n);
                line.append(&texto);
                body.append(&line);
            }

            if let Some(destino) = f.abrir {
                let rotulo = rotulo_abrir(destino);
                let btn = botao(&rotulo, Estilo::Normal);
                btn.set_halign(gtk::Align::Start);
                btn.set_margin_top(6);
                btn.connect_clicked(move |_| nav::ir_para(destino));
                body.append(&btn);
            }

            let holder = gtk::ListBoxRow::new();
            holder.set_activatable(false);
            holder.set_selectable(false);
            holder.set_child(Some(&body));
            row.add_row(&holder);

            g.add(&row);
            rows.push((row, haystack(&f), gi));
        }
        pagina = pagina.com(&g);
        groups.push(g);
    }
    pagina = pagina.com(&vazio);

    let widget = pagina.construir();
    let vazio_vis = vazio.clone();
    let groups_clone = groups.clone();

    busca.connect_search_changed(move |s| {
        let q = s.text().to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut any = vec![false; groups_clone.len()];
        let mut algum = false;
        for (row, hay, gi) in &rows {
            let show = words.is_empty() || words.iter().all(|w| hay.contains(w));
            row.set_visible(show);
            row.set_expanded(show && !words.is_empty());
            any[*gi] |= show;
            algum |= show;
        }
        for (g, show) in groups_clone.iter().zip(any) {
            g.set_visible(show);
        }
        let sem_resultado = !words.is_empty() && !algum;
        vazio_vis.set_visible(sem_resultado);
    });

    widget.connect_map(move |_| {
        for (label, template) in live.borrow().iter() {
            label.set_text(&resolve(template));
        }
    });

    widget
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testes_i18n::com_idioma;
    use std::collections::HashSet;

    fn marcadores_em(texto: &str) -> Vec<String> {
        let mut saida = Vec::new();
        let bytes = texto.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(fim) = texto[i + 1..].find('}') {
                    let id = &texto[i + 1..i + 1 + fim];
                    if !id.is_empty() {
                        saida.push(id.to_string());
                    }
                    i += fim + 2;
                    continue;
                }
            }
            i += 1;
        }
        saida
    }

    fn ids_marcador_validos() -> HashSet<String> {
        let mut ids: HashSet<String> = crate::ui::atalhos::ids().map(str::to_string).collect();
        ids.insert("historico".into());
        ids
    }

    fn textos_da_funcionalidade(f: &Funcionalidade) -> Vec<&str> {
        let mut v = vec![f.titulo.as_str(), f.resumo.as_str()];
        for p in &f.passos {
            v.push(p.as_str());
        }
        for k in &f.teclas {
            v.push(k.as_str());
        }
        v
    }

    #[test]
    fn marcadores_do_guia_sao_atalhos_conhecidos() {
        let validos = ids_marcador_validos();
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for grupo_dados in grupos() {
                    for f in &grupo_dados.itens {
                        for texto in textos_da_funcionalidade(f) {
                            for m in marcadores_em(texto) {
                                assert!(
                                    validos.contains(&m),
                                    "marcador {{{m}}} inválido em \"{texto}\" ({idioma})"
                                );
                            }
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn grupos_e_passos_do_guia_estao_completos() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for grupo_dados in grupos() {
                    assert!(
                        !grupo_dados.titulo.trim().is_empty(),
                        "grupo sem título ({idioma})"
                    );
                    for f in &grupo_dados.itens {
                        assert!(!f.passos.is_empty(), "funcionalidade sem passo ({idioma})");
                        for (i, p) in f.passos.iter().enumerate() {
                            assert!(
                                !p.trim().is_empty(),
                                "passo {} vazio em \"{}\" ({idioma})",
                                i + 1,
                                f.titulo
                            );
                        }
                    }
                }
            });
        }
    }

    /// Quando não acha a chave, o `t!` devolve a própria chave (às vezes com o idioma na frente). Os cartões
    /// usam chaves escritas dentro do `passos!`, que o teste de i18n não enxerga; este teste enxerga.
    #[test]
    fn nenhum_texto_do_guia_ficou_sem_traducao() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for grupo_dados in grupos() {
                    assert!(
                        !grupo_dados.titulo.contains("dash.guia"),
                        "grupo sem tradução: {} ({idioma})",
                        grupo_dados.titulo
                    );
                    for f in &grupo_dados.itens {
                        for texto in textos_da_funcionalidade(f) {
                            assert!(
                                !texto.contains("dash.guia"),
                                "texto sem tradução: {texto} ({idioma})"
                            );
                        }
                        if let Some(destino) = f.abrir {
                            let rotulo = rotulo_abrir(destino);
                            assert!(
                                !rotulo.contains("dash.guia"),
                                "rótulo sem tradução: {rotulo} ({idioma})"
                            );
                        }
                    }
                }
            });
        }
    }

    /// `rotulo_abrir` cai em "Abrir Geral" para o que não conhece; só Geral pode terminar assim de propósito.
    #[test]
    fn cada_botao_abrir_do_guia_tem_o_rotulo_do_seu_destino() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                let geral = rotulo_abrir(Destino::Geral);
                for grupo_dados in grupos() {
                    for f in &grupo_dados.itens {
                        let Some(destino) = f.abrir else { continue };
                        if destino != Destino::Geral {
                            assert_ne!(
                                rotulo_abrir(destino),
                                geral,
                                "\"{}\" abre {destino:?} mas o botão diz \"{geral}\" ({idioma})",
                                f.titulo
                            );
                        }
                    }
                }
            });
        }
    }

    /// Dois cartões com o mesmo título confundem a busca e quem lê.
    #[test]
    fn os_titulos_do_guia_nao_se_repetem() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                let mut vistos = HashSet::new();
                for grupo_dados in grupos() {
                    for f in &grupo_dados.itens {
                        assert!(
                            vistos.insert(f.titulo.clone()),
                            "título repetido no guia: \"{}\" ({idioma})",
                            f.titulo
                        );
                    }
                }
            });
        }
    }
}
