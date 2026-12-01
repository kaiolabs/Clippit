//! Grupos e auxiliares do corretor de texto (página Escrita e subpáginas).

use crate::ui::atalhos;
use crate::ui::backend::run_async;
use crate::ui::conf;
use crate::ui::corretor_conf::{
    idle_seconds_de, legenda_prova, ler_ultima_prova, montar_combo_idiomas,
    montar_combo_selo_posicao, montar_combo_selo_tamanho, montar_combo_threads, montar_combo_u32,
    nucleos_disp, parse_apps_ignorados, pausa_ms_de, rotulo_idle_preset, rotulo_idle_segundos,
    rotulo_palavras, rotulo_pausa_ms, rotulo_pausa_preset, rotulo_selo_some_preset,
    rotulo_selo_some_seg, rotulo_trecho_preset, selo_posicao_bruto, selo_some_de,
    selo_tamanho_bruto, threads_de, trecho_palavras_de, verificar_modo_conf, verificar_modo_de,
    verificar_sozinho_para, ListaCombo, VerificarModo, IDLE_VALORES, PAUSA_VALORES,
    SELO_SOME_VALORES, TRECHO_VALORES, VERIFICAR_MODOS_ORDEM,
};
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{
    grupo, linha_acao, linha_escolha, linha_liga_conf, linha_link, linha_link_resumo, Estilo,
};
use crate::ui::kit::nav::Destino;
use crate::ui::kit::selos;
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub fn corrector_cmd() -> std::path::PathBuf {
    clippit_core::tools::tool("clippit-correct")
}

fn ligar_combo(
    filling: &Rc<Cell<bool>>,
    row: &adw::ComboRow,
    lista: ListaCombo,
    gravar: Rc<dyn Fn(&str)>,
) {
    let refs: Vec<&str> = lista.rotulos.iter().map(String::as_str).collect();
    row.set_model(Some(&gtk::StringList::new(&refs)));
    let valores = Rc::new(lista.valores_conf);
    let indice = lista.indice as u32;
    let filling = filling.clone();
    filling.set(true);
    row.set_selected(indice);
    filling.set(false);
    row.connect_selected_notify(move |r| {
        if filling.get() {
            return;
        }
        if let Some(v) = valores.get(r.selected() as usize) {
            gravar(v);
        }
    });
}

fn combo_conf(
    filling: &Rc<Cell<bool>>,
    title: &str,
    subtitle: &str,
    lista: ListaCombo,
    chave: &'static str,
) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let gravar = Rc::new(move |v: &str| {
        ajustes::salvar_conf(chave, v);
    });
    ligar_combo(filling, &row, lista, gravar);
    row
}

pub fn interpretar_status(stdout: &str) -> (bool, String) {
    let s = stdout.trim();
    if s.is_empty() {
        eprintln!("corretor: status vazio (binário indisponível no QA)");
        return (
            false,
            t!("dash.escrita.status_erro_indisponivel").to_string(),
        );
    }
    let on = s.starts_with("ligado");
    let detail = s
        .split("rodando em ")
        .nth(1)
        .map(|d| {
            d.trim_end_matches(')')
                .replace("Vulkan1", &t!("dash.escrita.onde_gpu"))
                .replace("cpu", &t!("dash.escrita.onde_cpu"))
        })
        .unwrap_or_default();
    (on, detail)
}

pub fn gravar_verificar_modo(m: VerificarModo) {
    ajustes::salvar_conf_varios(&[
        ("verificar_modo", verificar_modo_conf(m)),
        (
            "verificar_sozinho",
            if verificar_sozinho_para(m) {
                "true"
            } else {
                "false"
            },
        ),
    ]);
}

pub fn grupo_corretor() -> adw::PreferencesGroup {
    let montando = Rc::new(Cell::new(false));
    let g = grupo(
        &t!("dash.escrita.corretor_grupo"),
        Some(&t!("dash.escrita.corretor_desc")),
    );
    g.add(&linha_liga_conf(
        &t!("dash.escrita.ativo_titulo"),
        &t!("dash.escrita.ativo_desc"),
        "ativo",
        true,
    ));
    let modo_atual = verificar_modo_de(
        conf::get("verificar_modo").as_deref(),
        conf::get("verificar_sozinho").as_deref(),
    );
    let ids: Vec<&str> = VERIFICAR_MODOS_ORDEM
        .iter()
        .map(|m| verificar_modo_conf(*m))
        .collect();
    let rotulos: Vec<String> = VERIFICAR_MODOS_ORDEM
        .iter()
        .map(|m| crate::ui::corretor_conf::rotulo_verificar_modo(*m).0)
        .collect();
    let modo = linha_escolha(
        &t!("dash.escrita.verificar_titulo"),
        &t!("dash.escrita.verificar_desc"),
        &ids.iter()
            .zip(rotulos.iter())
            .map(|(id, r)| (*id, r.as_str()))
            .collect::<Vec<_>>(),
        verificar_modo_conf(modo_atual),
        |id| {
            if let Some(m) = VERIFICAR_MODOS_ORDEM
                .iter()
                .find(|m| verificar_modo_conf(**m) == id)
            {
                gravar_verificar_modo(*m);
            }
        },
    );
    let _ = montando;
    g.add(&modo);
    g
}

pub fn grupo_o_que_corrigir() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.escrita.corrigir_grupo"),
        Some(&t!("dash.escrita.corrigir_desc")),
    );
    for (key, tit, sub) in [
        (
            "corrigir_ortografia",
            "dash.escrita.ortografia_titulo",
            "dash.escrita.ortografia_desc",
        ),
        (
            "corrigir_acentos",
            "dash.escrita.acentos_titulo",
            "dash.escrita.acentos_desc",
        ),
        (
            "corrigir_pontuacao",
            "dash.escrita.pontuacao_titulo",
            "dash.escrita.pontuacao_desc",
        ),
        (
            "corrigir_maiusculas",
            "dash.escrita.maiusculas_titulo",
            "dash.escrita.maiusculas_desc",
        ),
        (
            "corrigir_girias",
            "dash.escrita.girias_titulo",
            "dash.escrita.girias_desc",
        ),
    ] {
        g.add(&linha_liga_conf(&t!(tit), &t!(sub), key, true));
    }
    let montando = Rc::new(Cell::new(false));
    let idioma_v = conf::get("idiomas_corretor").unwrap_or_else(|| "pt,en".into());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.idiomas_linha_titulo"),
        &t!("dash.escrita.idiomas_linha_desc"),
        montar_combo_idiomas(&idioma_v),
        "idiomas_corretor",
    ));
    g
}

pub fn grupo_mais_ajustes() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.escrita.mais_titulo"),
        Some(&t!("dash.escrita.mais_desc")),
    );
    g.add(&linha_link_resumo(
        &t!("dash.nav.escrita_selo"),
        &t!("dash.escrita.link_selo_desc"),
        Destino::EscritaSelo,
        || {
            let tam = selo_tamanho_bruto(conf::get("selo_tamanho").as_deref());
            let pos = selo_posicao_bruto(conf::get("selo_posicao").as_deref());
            format!(
                "{} · {}",
                crate::ui::corretor_conf::rotulo_selo_tamanho(&tam),
                crate::ui::corretor_conf::rotulo_selo_posicao(&pos)
            )
        },
    ));
    g.add(&linha_link_resumo(
        &t!("dash.nav.escrita_apps"),
        &t!("dash.escrita.link_apps_desc"),
        Destino::EscritaApps,
        || {
            let n = parse_apps_ignorados(&conf::get("apps_ignorados").unwrap_or_default()).len();
            if n == 0 {
                t!("dash.escrita.resumo_nenhum_app").to_string()
            } else {
                t!("dash.escrita.resumo_n_apps", n = n).to_string()
            }
        },
    ));
    g.add(&linha_link_resumo(
        &t!("dash.nav.escrita_desempenho"),
        &t!("dash.escrita.link_desempenho_desc"),
        Destino::EscritaDesempenho,
        || {
            let pausa = pausa_ms_de(conf::get("pausa_ms").as_deref());
            let pausa_txt = crate::ui::corretor_conf::rotulo_pausa_preset(pausa);
            let flag = std::path::PathBuf::from(
                std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()),
            )
            .join("clippit-correct/modo-jogo");
            let jogo = if flag.exists() {
                t!("dash.escrita.resumo_jogo_ligado")
            } else {
                t!("dash.escrita.resumo_jogo_desligado")
            };
            format!("{pausa_txt} · {jogo}")
        },
    ));
    g.add(&linha_link_resumo(
        &t!("dash.nav.escrita_qualidade"),
        &t!("dash.escrita.link_qualidade_desc"),
        Destino::EscritaQualidade,
        resumo_ultima_prova,
    ));
    g
}

pub fn resumo_ultima_prova() -> String {
    let hist = dirs::data_dir()
        .unwrap_or_default()
        .join("clippit/aprendizado/prova-historico.jsonl");
    std::fs::read_to_string(&hist)
        .ok()
        .as_deref()
        .and_then(ler_ultima_prova)
        .map(|r| legenda_prova(&r))
        .unwrap_or_else(|| t!("dash.escrita.resumo_prova_sem").to_string())
}

pub fn grupo_selo() -> adw::PreferencesGroup {
    let montando = Rc::new(Cell::new(false));
    let g = grupo(
        &t!("dash.escrita.selo.grupo"),
        Some(&t!("dash.escrita.selo.grupo_desc")),
    );
    let tam = selo_tamanho_bruto(conf::get("selo_tamanho").as_deref());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.selo.tamanho_titulo"),
        &t!("dash.escrita.selo.tamanho_desc"),
        montar_combo_selo_tamanho(&tam),
        "selo_tamanho",
    ));
    let pos = selo_posicao_bruto(conf::get("selo_posicao").as_deref());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.selo.posicao_titulo"),
        &t!("dash.escrita.selo.posicao_desc"),
        montar_combo_selo_posicao(&pos),
        "selo_posicao",
    ));
    let some_v = selo_some_de(conf::get("selo_some_ok").as_deref());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.selo.some_titulo"),
        &t!("dash.escrita.selo.some_desc"),
        montar_combo_u32(
            some_v,
            &SELO_SOME_VALORES,
            rotulo_selo_some_preset,
            rotulo_selo_some_seg,
        ),
        "selo_some_ok",
    ));
    g
}

pub fn grupo_teclas_selo() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.escrita.selo.teclas_grupo"),
        Some(&t!("dash.escrita.selo.teclas_desc")),
    );
    g.add(&linha_tecla_editavel(
        &t!("dash.escrita.selo.abrir_titulo"),
        &t!("dash.escrita.selo.abrir_desc"),
        "sugestoes",
    ));
    let aplicar = linha_tecla_editavel(
        &t!("dash.escrita.selo.aplicar_titulo"),
        &t!(
            "dash.escrita.selo.aplicar_desc",
            tecla = t!("dash.escrita.selo.tecla_ctrl_s")
        ),
        "aplicar",
    );
    aplicar.add_suffix(&selos::tecla(&t!("dash.escrita.selo.tecla_ctrl_s")));
    g.add(&aplicar);
    g.add(&linha_tecla_fixa(
        &t!("dash.escrita.selo.fechar_titulo"),
        &t!("dash.escrita.selo.fechar_desc"),
        &[&t!("dash.escrita.selo.tecla_esc")],
    ));
    g.add(&linha_tecla_fixa(
        &t!("dash.escrita.selo.desfazer_titulo"),
        &t!("dash.escrita.selo.desfazer_desc"),
        &[&t!("dash.escrita.selo.tecla_ctrl_z")],
    ));
    g
}

fn linha_tecla_editavel(titulo: &str, subtitulo: &str, id_atalho: &str) -> adw::ActionRow {
    let linha = adw::ActionRow::new();
    linha.set_title(titulo);
    linha.set_subtitle(subtitulo);
    linha.add_suffix(&selos::tecla(&atalhos::pretty(&atalhos::current(
        id_atalho,
    ))));
    linha.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    linha.set_activatable(true);
    linha.connect_activated(|_| crate::ui::kit::nav::ir_para(Destino::Atalhos));
    linha
}

fn linha_tecla_fixa(titulo: &str, subtitulo: &str, teclas: &[&str]) -> adw::ActionRow {
    let linha = adw::ActionRow::new();
    linha.set_title(titulo);
    if !subtitulo.is_empty() {
        linha.set_subtitle(subtitulo);
    }
    let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    caixa.set_valign(gtk::Align::Center);
    for (i, tecla) in teclas.iter().enumerate() {
        if i > 0 {
            let ou = gtk::Label::new(Some(&t!("dash.escrita.selo.tecla_ou")));
            ou.add_css_class("dim-label");
            caixa.append(&ou);
        }
        caixa.append(&selos::tecla(tecla));
    }
    linha.add_suffix(&caixa);
    linha
}

pub fn grupo_tempos() -> adw::PreferencesGroup {
    let montando = Rc::new(Cell::new(false));
    let g = grupo(
        &t!("dash.escrita.desempenho.tempos_grupo"),
        Some(&t!("dash.escrita.desempenho.tempos_desc")),
    );
    let pausa_v = pausa_ms_de(conf::get("pausa_ms").as_deref());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.desempenho.pausa_titulo"),
        &t!("dash.escrita.desempenho.pausa_desc"),
        montar_combo_u32(
            pausa_v,
            &PAUSA_VALORES,
            rotulo_pausa_preset,
            rotulo_pausa_ms,
        ),
        "pausa_ms",
    ));
    let trecho_v = trecho_palavras_de(conf::get("trecho_palavras").as_deref());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.desempenho.trecho_titulo"),
        &t!("dash.escrita.desempenho.trecho_desc"),
        montar_combo_u32(
            trecho_v,
            &TRECHO_VALORES,
            rotulo_trecho_preset,
            rotulo_palavras,
        ),
        "trecho_palavras",
    ));
    g
}

pub fn grupo_modelo_local() -> (adw::PreferencesGroup, Rc<dyn Fn()>) {
    let montando = Rc::new(Cell::new(false));
    let g = grupo(
        &t!("dash.escrita.desempenho.modelo_grupo"),
        Some(&t!("dash.escrita.desempenho.modelo_desc")),
    );
    g.add(&linha_link(
        &t!("dash.escrita.desempenho.modelos_link_titulo"),
        &t!("dash.escrita.desempenho.modelos_link_desc"),
        Destino::IaModelos,
    ));

    let flag = std::path::PathBuf::from(
        std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()),
    )
    .join("clippit-correct/modo-jogo");
    let jogo = adw::ActionRow::new();
    jogo.set_title(&t!("dash.escrita.desempenho.jogo_titulo"));
    jogo.set_subtitle(&format!(
        "{} · {}",
        t!("dash.escrita.desempenho.jogo_desc"),
        atalhos::pretty(&atalhos::current("modo_jogo"))
    ));
    let game_sw = gtk::Switch::new();
    game_sw.set_valign(gtk::Align::Center);
    game_sw.set_active(flag.exists());
    {
        let flag = flag.clone();
        game_sw.connect_state_set(move |_, on| {
            if on != flag.exists() {
                let _ = std::process::Command::new(corrector_cmd())
                    .args(["--modo-jogo", if on { "on" } else { "off" }])
                    .spawn();
            }
            gtk::glib::Propagation::Proceed
        });
    }
    {
        let game_sw = game_sw.clone();
        gtk::glib::timeout_add_seconds_local(2, move || {
            if game_sw.root().is_none() {
                return gtk::glib::ControlFlow::Break;
            }
            let on = flag.exists();
            if game_sw.is_active() != on {
                game_sw.set_state(on);
                game_sw.set_active(on);
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    jogo.add_suffix(&game_sw);
    jogo.set_activatable_widget(Some(&game_sw));
    g.add(&jogo);

    let status = adw::ActionRow::new();
    status.set_title(&t!("dash.escrita.desempenho.status_titulo"));
    let pill = gtk::Label::new(None);
    pill.add_css_class("clip-pill");
    pill.set_valign(gtk::Align::Center);
    let stop = gtk::Button::with_label(&t!("dash.escrita.desempenho.parar_agora"));
    stop.add_css_class("clip-btn");
    stop.set_valign(gtk::Align::Center);
    status.add_suffix(&pill);
    status.add_suffix(&stop);

    let status_em_andamento = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let pill = pill.clone();
        let status = status.clone();
        let stop = stop.clone();
        let em_andamento = status_em_andamento.clone();
        Rc::new(move || {
            if em_andamento.get() {
                return;
            }
            em_andamento.set(true);
            let pill = pill.clone();
            let status = status.clone();
            let stop = stop.clone();
            let em_andamento = em_andamento.clone();
            run_async(&["--status"], move |s| {
                let (on, detail) = interpretar_status(&s);
                let rotulo = if on {
                    t!("dash.escrita.desempenho.status_ligado").to_string()
                } else {
                    t!("dash.escrita.desempenho.status_desligado").to_string()
                };
                pill.set_text(&rotulo);
                pill.remove_css_class(if on { "off" } else { "on" });
                pill.add_css_class(if on { "on" } else { "off" });
                let subt = if on {
                    detail
                } else {
                    t!("dash.escrita.desempenho.status_so_retoma").to_string()
                };
                status.set_subtitle(&subt);
                stop.set_sensitive(on);
                em_andamento.set(false);
            });
        })
    };
    refresh();
    {
        let refresh = refresh.clone();
        let em_andamento = status_em_andamento.clone();
        stop.connect_clicked(move |_| {
            if em_andamento.get() {
                return;
            }
            em_andamento.set(true);
            let refresh = refresh.clone();
            let em_andamento = em_andamento.clone();
            run_async(&["--stop"], move |_| {
                em_andamento.set(false);
                refresh();
            });
        });
    }
    g.add(&status);

    let idle_v = idle_seconds_de(conf::get("idle_seconds").as_deref());
    g.add(&combo_conf(
        &montando,
        &t!("dash.escrita.desempenho.idle_titulo"),
        &t!("dash.escrita.desempenho.idle_desc"),
        montar_combo_u32(
            idle_v,
            &IDLE_VALORES,
            rotulo_idle_preset,
            rotulo_idle_segundos,
        ),
        "idle_seconds",
    ));

    let nucleos = nucleos_disp();
    let threads_atual = threads_de(conf::get("threads").as_deref());
    let threads_lista = montar_combo_threads(threads_atual, nucleos);
    let threads_row = adw::ComboRow::new();
    threads_row.set_title(&t!("dash.escrita.desempenho.threads_titulo"));
    threads_row.set_subtitle(&t!("dash.escrita.desempenho.threads_desc"));
    let gravar_threads = Rc::new(|v: &str| ajustes::salvar_conf("threads", v));
    ligar_combo(&montando, &threads_row, threads_lista, gravar_threads);
    g.add(&threads_row);

    let pill_timer = pill.clone();
    let refresh_timer = refresh.clone();
    gtk::glib::timeout_add_seconds_local(3, move || {
        if pill_timer.root().is_none() {
            return gtk::glib::ControlFlow::Break;
        }
        refresh_timer();
        gtk::glib::ControlFlow::Continue
    });

    (g, refresh)
}

pub fn grupo_qualidade(_widget_pai: &impl gtk::prelude::IsA<gtk::Widget>) -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.escrita.qualidade.grupo"),
        Some(&t!("dash.escrita.qualidade.grupo_desc")),
    );
    let prova_holder: Rc<RefCell<Option<adw::ActionRow>>> = Rc::default();
    let atualizar_nota = {
        let prova_holder = prova_holder.clone();
        Rc::new(move || {
            if let Some(row) = prova_holder.borrow().as_ref() {
                row.set_subtitle(&resumo_ultima_prova());
            }
        })
    };
    let prova = linha_acao(
        &t!("dash.escrita.qualidade.nota_titulo"),
        &resumo_ultima_prova(),
        &t!("dash.escrita.qualidade.rodar"),
        Estilo::Principal,
        {
            let prova_holder = prova_holder.clone();
            let atualizar = atualizar_nota.clone();
            move |btn| {
                let Some(linha) = prova_holder.borrow().as_ref().cloned() else {
                    return;
                };
                btn.set_sensitive(false);
                linha.set_subtitle(&t!("dash.escrita.qualidade.rodando"));
                let btn = btn.clone();
                let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
                std::thread::spawn(move || {
                    let ok = std::process::Command::new(corrector_cmd())
                        .arg("--prova")
                        .output()
                        .map(|_| ())
                        .map_err(|e| {
                            eprintln!("prova: {e}");
                            t!("dash.escrita.qualidade.erro_servico").to_string()
                        });
                    let _ = tx.send(ok);
                });
                let atualizar = atualizar.clone();
                gtk::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
                    if let Ok(res) = rx.try_recv() {
                        btn.set_sensitive(true);
                        if let Err(msg) = res {
                            linha.set_subtitle(&msg);
                        } else {
                            atualizar();
                        }
                        return gtk::glib::ControlFlow::Break;
                    }
                    gtk::glib::ControlFlow::Continue
                });
            }
        },
    );
    *prova_holder.borrow_mut() = Some(prova.clone());
    g.add(&prova);
    g
}
