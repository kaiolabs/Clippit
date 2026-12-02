//! Assistente de resposta: sugere a próxima mensagem a partir da conversa em foco.

use crate::ui::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::arquivos;
use crate::ui::kit::dialogos;
use crate::ui::kit::linhas::{
    botao, grupo, grupo_com_acao, linha_acao, linha_info, linha_liga_conf, linha_link, linha_texto,
    nota, Estilo,
};
use crate::ui::kit::nav::Destino;
use crate::ui::kit::Pagina;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

/// Função sem argumentos que várias partes da página guardam (atualizar um resumo, refazer uma lista).
type Refazer = Rc<dyn Fn()>;

struct Ctx {
    name: String,
    apps: Vec<String>,
    preview: String,
    path: std::path::PathBuf,
}

fn load_contexts() -> Vec<Ctx> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(conf::contexts_dir()) {
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("md") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let mut lines = text.lines();
            let mut apps = Vec::new();
            let mut first = lines.next().unwrap_or("").to_string();
            if first.to_lowercase().starts_with("apps:") {
                apps = first[5..]
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect();
                first = lines.next().unwrap_or("").to_string();
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("?")
                .to_string();
            out.push(Ctx {
                name,
                apps,
                preview: first.trim().chars().take(90).collect(),
                path,
            });
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

fn subtitulo_contexto(ctx: &Ctx) -> String {
    let auto = if ctx.apps.is_empty() {
        t!("dash.assistente.contextos_auto_manual").to_string()
    } else {
        t!(
            "dash.assistente.contextos_auto_em",
            apps = ctx.apps.join(", ")
        )
        .to_string()
    };
    if ctx.preview.is_empty() {
        auto
    } else {
        format!("{auto} · {}", ctx.preview)
    }
}

fn learned_json() -> (u64, u64, u64, u64, u64, std::path::PathBuf) {
    let cmd = clippit_core::tools::tool("clippit-correct");
    let out = std::process::Command::new(&cmd).arg("--learned").output();
    let text = out
        .as_ref()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let servico_ok = out.as_ref().map(|o| o.status.success()).unwrap_or(false);
    if !servico_ok && text.is_empty() {
        eprintln!("assistente: serviço indisponível ao ler aprendizado");
    }
    let num = |key: &str| -> u64 {
        text.split(&format!("\"{key}\": "))
            .nth(1)
            .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    let dir = dirs::data_dir()
        .unwrap_or_default()
        .join("clippit")
        .join("aprendizado");
    (
        num("respostas"),
        num("editadas"),
        num("palavras"),
        num("trocas"),
        num("pessoas"),
        dir,
    )
}

fn resumo_aprendido() -> String {
    let (resp, edit, words, fixes, ppl, _) = learned_json();
    t!(
        "dash.assistente.aprendido_resumo",
        resp = resp,
        edit = edit,
        ppl = ppl,
        words = words,
        fixes = fixes
    )
    .to_string()
}

fn sanitize_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect()
}

fn criar_contexto(nome: &str) -> Option<std::path::PathBuf> {
    let name = sanitize_name(nome);
    if name.is_empty() {
        return None;
    }
    let dir = conf::contexts_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.md"));
    if !path.exists() {
        let _ = std::fs::write(
            &path,
            "apps: \nDescreva o tom e quem você é nesta conversa.\n\nInformações que a IA pode usar:\n- \n\nRegras:\n- \n",
        );
    }
    Some(path)
}

fn janela_novo_contexto(origem: &impl IsA<gtk::Widget>, ao_criar: Refazer) {
    let win = adw::Window::new();
    win.set_title(Some(&t!("dash.assistente.contextos_novo_titulo")));
    win.set_modal(true);
    win.set_default_size(420, 200);
    win.add_css_class("clippit-dashboard");
    if let Some(pai) = crate::ui::janela_de_cima(origem) {
        win.set_transient_for(Some(&pai));
    }

    let campo = adw::EntryRow::new();
    campo.set_title(&t!("dash.assistente.contextos_novo_campo"));
    campo.set_show_apply_button(true);
    campo.set_margin_start(16);
    campo.set_margin_end(16);
    campo.set_margin_top(8);
    campo.set_margin_bottom(8);

    let tentar_criar = {
        let (win, campo, ao_criar) = (win.clone(), campo.clone(), ao_criar.clone());
        Rc::new(move || {
            if let Some(path) = criar_contexto(&campo.text()) {
                conf::open(&path);
                ao_criar();
                win.close();
            }
        })
    };
    campo.connect_apply({
        let tentar = tentar_criar.clone();
        move |_| tentar()
    });
    campo.connect_activate({
        let tentar = tentar_criar.clone();
        move |_| tentar()
    });

    let barra = adw::HeaderBar::new();
    let fechar = gtk::Button::with_label(&t!("kit.cancelar"));
    fechar.connect_clicked({
        let win = win.clone();
        move |_| win.close()
    });
    barra.pack_end(&fechar);
    let ok = gtk::Button::with_label(&t!("dash.assistente.contextos_novo_criar"));
    ok.add_css_class("suggested-action");
    ok.connect_clicked({
        let tentar = tentar_criar.clone();
        move |_| tentar()
    });
    barra.pack_end(&ok);

    let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
    raiz.append(&barra);
    raiz.append(&campo);
    win.set_content(Some(&raiz));
    win.present();
    campo.grab_focus();
}

fn preencher_contextos(grupo: &adw::PreferencesGroup, linhas: &Rc<RefCell<Vec<adw::ActionRow>>>) {
    for r in linhas.borrow_mut().drain(..) {
        grupo.remove(&r);
    }
    let contexts = load_contexts();
    if contexts.is_empty() {
        let row = linha_info(
            &t!("dash.assistente.contextos_vazio_titulo"),
            &t!("dash.assistente.contextos_vazio_desc"),
        );
        grupo.add(&row);
        linhas.borrow_mut().push(row);
        return;
    }
    for ctx in contexts {
        let row = adw::ActionRow::new();
        row.set_title(&ctx.name);
        row.set_subtitle(&subtitulo_contexto(&ctx));
        let edit = gtk::Button::from_icon_name("document-edit-symbolic");
        edit.add_css_class("flat");
        edit.set_valign(gtk::Align::Center);
        edit.set_tooltip_text(Some(&t!("dash.assistente.contextos_editar")));
        edit.update_property(&[gtk::accessible::Property::Label(&t!(
            "dash.assistente.contextos_editar"
        ))]);
        let path_edit = ctx.path.clone();
        edit.connect_clicked(move |_| conf::open(&path_edit));
        let rm = gtk::Button::from_icon_name("user-trash-symbolic");
        rm.add_css_class("flat");
        rm.set_valign(gtk::Align::Center);
        rm.set_tooltip_text(Some(&t!("dash.assistente.contextos_apagar")));
        rm.update_property(&[gtk::accessible::Property::Label(&t!(
            "dash.assistente.contextos_apagar"
        ))]);
        let (grupo_rm, linhas_rm, nome, path) = (
            grupo.clone(),
            linhas.clone(),
            ctx.name.clone(),
            ctx.path.clone(),
        );
        rm.connect_clicked({
            let path = path.clone();
            let grupo_rm = grupo_rm.clone();
            let linhas_rm = linhas_rm.clone();
            move |b| {
                let path = path.clone();
                let grupo_rm = grupo_rm.clone();
                let linhas_rm = linhas_rm.clone();
                dialogos::confirmar(
                    b,
                    &t!("dash.assistente.contextos_apagar_titulo", nome = nome),
                    &t!("dash.assistente.contextos_apagar_corpo"),
                    &t!("dash.assistente.contextos_apagar_confirmar"),
                    true,
                    move || {
                        let _ = std::fs::remove_file(&path);
                        preencher_contextos(&grupo_rm, &linhas_rm);
                    },
                );
            }
        });
        row.add_suffix(&edit);
        row.add_suffix(&rm);
        row.set_activatable_widget(Some(&edit));
        grupo.add(&row);
        linhas.borrow_mut().push(row);
    }
}

pub fn create_page() -> gtk::Widget {
    let tecla = super::atalhos::pretty(&super::atalhos::current("assistente"));
    let desc = t!("dash.assistente.pagina_desc", atalho = tecla);

    let voce = grupo(&t!("dash.assistente.como_funciona_grupo"), None);
    voce.add(&linha_link(
        &t!("dash.assistente.atalho_titulo"),
        &t!("dash.assistente.atalho_resumo", tecla = tecla),
        Destino::Atalhos,
    ));
    let nomes = grupo(
        &t!("dash.assistente.nomes_titulo"),
        Some(&t!("dash.assistente.nomes_desc")),
    );
    nomes.add(&linha_texto(
        &t!("dash.assistente.nomes_campo"),
        &conf::get("nomes").unwrap_or_default(),
        |texto| ajustes::salvar_conf("nomes", texto.trim()),
    ));

    let btn_novo = botao(&t!("dash.assistente.contextos_novo"), Estilo::Normal);
    let ctx_grupo = grupo_com_acao(
        &t!("dash.assistente.contextos_grupo"),
        Some(&t!("dash.assistente.contextos_desc")),
        &btn_novo,
    );
    let linhas_ctx: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let refazer_ctx: Refazer = {
        let (g, l) = (ctx_grupo.clone(), linhas_ctx.clone());
        Rc::new(move || preencher_contextos(&g, &l))
    };
    btn_novo.connect_clicked({
        let refazer = refazer_ctx.clone();
        move |b| janela_novo_contexto(b, refazer.clone())
    });
    refazer_ctx();
    ctx_grupo.add(&linha_acao(
        &t!("dash.assistente.contextos_abrir_pasta"),
        &t!("dash.assistente.contextos_abrir_pasta_resumo"),
        &t!("dash.assistente.contextos_abrir_pasta_botao"),
        Estilo::Normal,
        |_| {
            let dir = conf::contexts_dir();
            let _ = std::fs::create_dir_all(&dir);
            conf::open(&dir);
        },
    ));

    let aprendizado = grupo(
        &t!("dash.assistente.aprendizado_grupo"),
        Some(&t!("dash.assistente.aprendizado_desc")),
    );
    aprendizado.add(&linha_liga_conf(
        &t!("dash.assistente.aprender_titulo"),
        &t!("dash.assistente.aprender_desc"),
        "aprender",
        true,
    ));
    let linha_resumo = Rc::new(RefCell::new(linha_info(
        &t!("dash.assistente.aprendido_titulo"),
        &resumo_aprendido(),
    )));
    aprendizado.add(&*linha_resumo.borrow());
    let linha_aprendido = linha_acao(
        &t!("dash.assistente.aprendido_pasta_titulo"),
        &t!("dash.assistente.aprendido_pasta_desc"),
        &t!("dash.assistente.aprendido_ver"),
        Estilo::Normal,
        |_| {
            let (.., dir) = learned_json();
            let _ = std::fs::create_dir_all(&dir);
            conf::open(&dir);
        },
    );
    let apagar_ao_clicar: Rc<RefCell<Option<Refazer>>> = Rc::default();
    let linha_apagar = linha_acao(
        &t!("dash.assistente.aprendido_apagar"),
        &t!("dash.assistente.aprendido_apagar_resumo"),
        &t!("dash.assistente.aprendido_apagar_confirmar"),
        Estilo::Perigo,
        {
            let apagar_ao_clicar = apagar_ao_clicar.clone();
            move |b| {
                let refresh = apagar_ao_clicar
                    .borrow()
                    .clone()
                    .unwrap_or_else(|| Rc::new(|| {}));
                dialogos::confirmar(
                    b,
                    &t!("dash.assistente.aprendido_apagar_titulo"),
                    &t!("dash.assistente.aprendido_apagar_corpo"),
                    &t!("dash.assistente.aprendido_apagar_confirmar"),
                    true,
                    move || {
                        let (.., dir) = learned_json();
                        let _ = std::fs::remove_dir_all(&dir);
                        refresh();
                    },
                );
            }
        },
    );
    {
        let linha_resumo = linha_resumo.clone();
        let sensibilidade_aprendido = linha_aprendido.clone();
        let sensibilidade_apagar = linha_apagar.clone();
        let mapa_aprendido = linha_aprendido.clone();
        let refresh: Refazer = Rc::new(move || {
            linha_resumo.borrow().set_subtitle(&resumo_aprendido());
            let (resp, _, words, fixes, ppl, _) = learned_json();
            let tem_algo = resp + words + fixes + ppl > 0;
            sensibilidade_aprendido.set_sensitive(tem_algo);
            sensibilidade_apagar.set_sensitive(tem_algo);
        });
        *apagar_ao_clicar.borrow_mut() = Some(refresh.clone());
        refresh();
        let refresh_map = refresh.clone();
        mapa_aprendido.connect_map(move |_| refresh_map());
    }
    aprendizado.add(&linha_aprendido);
    aprendizado.add(&linha_apagar);

    let treino_holder: Rc<RefCell<Option<adw::ActionRow>>> = Rc::default();
    let linha_treino = linha_acao(
        &t!("dash.assistente.treino_titulo"),
        &t!("dash.assistente.treino_desc"),
        &t!("dash.assistente.treino_exportar"),
        Estilo::Normal,
        {
            let treino_holder = treino_holder.clone();
            move |btn| {
                let cmd = clippit_core::tools::tool("clippit-correct");
                let treino_holder = treino_holder.clone();
                arquivos::salvar_como(
                    btn,
                    &t!("dash.assistente.treino_exportar"),
                    "clippit-treino.jsonl",
                    move |dest| {
                        let cmd = cmd.clone();
                        let treino_holder = treino_holder.clone();
                        let subtitulo = if let Ok(o) = std::process::Command::new(&cmd)
                            .arg("--exportar-treino")
                            .arg(dest.to_string_lossy().as_ref())
                            .output()
                        {
                            let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if text.is_empty() {
                                None
                            } else {
                                Some(
                                    t!(
                                        "dash.assistente.treino_ok",
                                        detalhe = text.replace('\n', " ")
                                    )
                                    .to_string(),
                                )
                            }
                        } else {
                            eprintln!("assistente: exportar treino falhou");
                            Some(t!("dash.assistente.servico_indisponivel").to_string())
                        };
                        if let Some(sub) = subtitulo {
                            if let Some(row) = treino_holder.borrow().as_ref() {
                                row.set_subtitle(&sub);
                            }
                        }
                    },
                );
            }
        },
    );
    *treino_holder.borrow_mut() = Some(linha_treino.clone());
    aprendizado.add(&linha_treino);

    let pagina = Pagina::nova()
        .com(&nota(&desc))
        .com(&voce)
        .com(&nomes)
        .com(&ctx_grupo)
        .com(&aprendizado)
        .construir();
    pagina.connect_map(move |_| refazer_ctx());
    pagina
}
