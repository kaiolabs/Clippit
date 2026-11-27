//! Página "Provedores de IA": nuvem, chaves, OAuth e escolha de modelos remotos.

use super::backend::{restart_ai, run_async, run_async_stdin, stream};
use super::conf;
use super::ia_ref::{
    argv_provedor_modelos, format_uso_hoje, parse_json_resposta, provedor_pronto, referencia_nuvem,
    selo_localidade, subtitulo_estado_provedor, subtitulo_modelo_lista, TAREFAS,
};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

type AtualizarLista = Rc<dyn Fn()>;
type SlotAtualizar = Rc<RefCell<Option<AtualizarLista>>>;

const CONSENTIMENTO_NUVEM: &str = "Ao ligar a nuvem, estas tarefas podem enviar texto ao provedor que você escolher:\n\n\
• Corretor: o texto que você digita em qualquer campo (depois da checagem do dicionário)\n\
• Chat: suas perguntas, o resultado das ferramentas (arquivos, área de transferência, comandos) e os prints que pedir\n\
• Assistente: a conversa na tela (texto lido por OCR e o print)\n\
• Ações no texto: o texto selecionado\n\
• Doutor: trechos dos logs do Clippit";

/// Pede consentimento antes de ligar a nuvem ou de gravar um modelo remoto com a nuvem desligada.
pub fn consentir_nuvem(parent: Option<&gtk::Window>, on_ok: Rc<dyn Fn()>, on_cancel: Rc<dyn Fn()>) {
    let dialog = adw::MessageDialog::new(
        parent,
        Some("Ligar provedores na nuvem?"),
        Some(CONSENTIMENTO_NUVEM),
    );
    dialog.add_response("cancelar", "Cancelar");
    dialog.add_response("ligar", "Ligar a nuvem");
    dialog.set_default_response(Some("cancelar"));
    dialog.connect_response(None, move |d, resp| {
        if resp == "ligar" {
            conf::set("nuvem", "true");
            on_ok();
        } else {
            on_cancel();
        }
        d.close();
    });
    dialog.present();
}

/// Abre o seletor de modelos de um provedor (reutilizado pela página Modelos).
pub fn escolher_modelo_nuvem(
    parent: Option<gtk::Window>,
    provedor_id: Option<&str>,
    tarefa_id: Option<&str>,
    oferecer_corretor: bool,
    on_done: Rc<dyn Fn(bool)>,
) {
    let precisa_consentir = !conf::get_bool("nuvem", false);
    let prov = provedor_id.map(str::to_string);
    let tarefa = tarefa_id.map(str::to_string);
    let parent2 = parent.clone();
    let on_done_abrir = on_done.clone();
    let abrir: Rc<dyn Fn()> = Rc::new(move || {
        abrir_seletor_modelos(
            parent2.clone(),
            prov.as_deref(),
            tarefa.as_deref(),
            oferecer_corretor,
            on_done_abrir.clone(),
        );
    });
    if precisa_consentir {
        let on_cancel = {
            let on_done = on_done.clone();
            Rc::new(move || on_done(false))
        };
        consentir_nuvem(parent.as_ref(), abrir.clone(), on_cancel);
    } else {
        abrir();
    }
}

fn abrir_seletor_modelos(
    parent: Option<gtk::Window>,
    provedor_id: Option<&str>,
    tarefa_inicial: Option<&str>,
    oferecer_corretor: bool,
    on_done: Rc<dyn Fn(bool)>,
) {
    let titulo_prov = provedor_id.unwrap_or("escolha o provedor");
    let win = adw::Window::new();
    win.set_title(Some(&format!("Modelos — {titulo_prov}")));
    win.set_default_width(520);
    win.set_default_height(560);
    win.set_modal(true);
    if let Some(p) = parent.as_ref() {
        win.set_transient_for(Some(p));
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new("Escolher modelo", titulo_prov)));
    root.append(&header);
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_vexpand(true);
    root.append(&page);

    let prov_row = adw::ComboRow::new();
    prov_row.set_title("Provedor");
    prov_row.set_visible(provedor_id.is_none());
    page.append(&prov_row);

    let provedor_ativo: Rc<RefCell<String>> =
        Rc::new(RefCell::new(provedor_id.unwrap_or("").to_string()));

    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Buscar modelo"));
    search.set_margin_start(12);
    search.set_margin_end(12);
    search.set_margin_top(8);
    page.append(&search);

    let filtros = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    filtros.set_margin_start(12);
    filtros.set_margin_end(12);
    filtros.set_margin_top(6);
    let cb_gratis = gtk::CheckButton::with_label("Grátis");
    let cb_tools = gtk::CheckButton::with_label("Com ferramentas");
    let cb_visao = gtk::CheckButton::with_label("Com visão");
    filtros.append(&cb_gratis);
    filtros.append(&cb_tools);
    filtros.append(&cb_visao);
    page.append(&filtros);

    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_vexpand(true);
    scrolled.set_margin_top(8);
    let lista = gtk::ListBox::new();
    lista.add_css_class("boxed-list");
    scrolled.set_child(Some(&lista));
    page.append(&scrolled);

    let status = gtk::Label::new(None);
    status.set_margin_start(12);
    status.set_margin_end(12);
    status.set_halign(gtk::Align::Start);
    page.append(&status);

    let rodape = adw::PreferencesGroup::new();
    let tarefa_row = adw::ComboRow::new();
    tarefa_row.set_title("Usar na tarefa");
    let mut tarefas_disp: Vec<(&str, &str)> = Vec::new();
    for (id, nome, _) in TAREFAS {
        if *id == "corretor" && !oferecer_corretor {
            continue;
        }
        tarefas_disp.push((id, nome));
    }
    let nomes: Vec<&str> = tarefas_disp.iter().map(|(_, n)| *n).collect();
    tarefa_row.set_model(Some(&gtk::StringList::new(&nomes)));
    let sel = tarefa_inicial
        .and_then(|t| tarefas_disp.iter().position(|(id, _)| *id == t))
        .unwrap_or(0) as u32;
    tarefa_row.set_selected(sel);
    rodape.add(&tarefa_row);

    let usar = gtk::Button::with_label("Usar este modelo");
    usar.add_css_class("suggested-action");
    usar.set_margin_start(12);
    usar.set_margin_end(12);
    usar.set_margin_top(8);
    usar.set_margin_bottom(12);
    usar.set_sensitive(false);
    page.append(&rodape);
    page.append(&usar);

    let modelo_escolhido: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let carregar = {
        let (
            search,
            cb_gratis,
            cb_tools,
            cb_visao,
            lista,
            status,
            provedor_ativo,
            usar,
            modelo_escolhido,
        ) = (
            search.clone(),
            cb_gratis.clone(),
            cb_tools.clone(),
            cb_visao.clone(),
            lista.clone(),
            status.clone(),
            provedor_ativo.clone(),
            usar.clone(),
            modelo_escolhido.clone(),
        );
        Rc::new(move || {
            let pid = provedor_ativo.borrow().clone();
            if pid.is_empty() {
                return;
            }
            usar.set_sensitive(false);
            *modelo_escolhido.borrow_mut() = None;
            while let Some(c) = lista.first_child() {
                lista.remove(&c);
            }
            status.set_text("Carregando…");
            let busca = search.text();
            let argv = argv_provedor_modelos(
                &pid,
                cb_gratis.is_active(),
                cb_tools.is_active(),
                cb_visao.is_active(),
                (!busca.is_empty()).then(|| busca.as_str()),
                false,
            );
            let refs: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
            let (lista, status) = (lista.clone(), status.clone());
            run_async(&refs, move |out| {
                let v = parse_json_resposta(&out);
                if v.is_null() {
                    status.set_text("Não consegui falar com o Clippit");
                    return;
                }
                if let Some(e) = v["erro"].as_str() {
                    status.set_text(e);
                } else if v["do_cache"].as_bool() == Some(true)
                    || v["apenas_sugeridos"].as_bool() == Some(true)
                {
                    if let Some(e) = v["erro"].as_str() {
                        status.set_text(e);
                    } else {
                        status.set_text("Lista do cache — pode estar desatualizada");
                    }
                } else {
                    status.set_text("");
                }
                for m in v["modelos"].as_array().into_iter().flatten() {
                    let row = adw::ActionRow::new();
                    let mid = m["id"].as_str().unwrap_or("");
                    row.set_widget_name(mid);
                    row.set_title(m["nome"].as_str().unwrap_or(mid));
                    row.set_subtitle(&subtitulo_modelo_lista(m));
                    lista.append(&row);
                }
            });
        })
    };
    if !provedor_ativo.borrow().is_empty() {
        carregar();
    }

    if provedor_id.is_none() {
        run_async(&["--provedores"], {
            let prov_row = prov_row.clone();
            let provedor_ativo = provedor_ativo.clone();
            let carregar = carregar.clone();
            move |out| {
                let v = parse_json_resposta(&out);
                let ids: Vec<&str> = v["provedores"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|p| p["id"].as_str()).collect())
                    .unwrap_or_default();
                let nomes: Vec<&str> = v["provedores"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p["nome"].as_str().or_else(|| p["id"].as_str()))
                            .collect()
                    })
                    .unwrap_or_default();
                if nomes.is_empty() {
                    return;
                }
                prov_row.set_model(Some(&gtk::StringList::new(&nomes)));
                *provedor_ativo.borrow_mut() = ids.first().copied().unwrap_or("").to_string();
                carregar();
                prov_row.connect_selected_notify({
                    let provedor_ativo = provedor_ativo.clone();
                    let carregar = carregar.clone();
                    let ids = ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
                    move |r| {
                        if let Some(id) = ids.get(r.selected() as usize) {
                            *provedor_ativo.borrow_mut() = id.clone();
                            carregar();
                        }
                    }
                });
            }
        });
    }

    let debounce: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let agenda_busca = {
        let (carregar, debounce) = (carregar.clone(), debounce.clone());
        move || {
            if let Some(id) = debounce.borrow_mut().take() {
                id.remove();
            }
            let carregar = carregar.clone();
            *debounce.borrow_mut() = Some(gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(400),
                move || carregar(),
            ));
        }
    };
    search.connect_search_changed(move |_| agenda_busca());
    {
        let carregar = carregar.clone();
        cb_gratis.connect_toggled(move |_| carregar());
    }
    {
        let carregar = carregar.clone();
        cb_tools.connect_toggled(move |_| carregar());
    }
    {
        let carregar = carregar.clone();
        cb_visao.connect_toggled(move |_| carregar());
    }

    let sel_modelo = modelo_escolhido.clone();
    let usar_sel = usar.clone();
    lista.connect_row_selected(move |_, row| {
        let mid = row.and_then(|r| {
            r.child()
                .map(|w| w.widget_name().to_string())
                .filter(|n| !n.is_empty())
        });
        if let Some(m) = mid {
            *sel_modelo.borrow_mut() = Some(m);
            usar_sel.set_sensitive(true);
        }
    });

    let tarefas_vec: Vec<(String, String)> = tarefas_disp
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let (provedor_ativo, usar2, tarefa_row, modelo_escolhido, win2, on_done) = (
        provedor_ativo.clone(),
        usar.clone(),
        tarefa_row.clone(),
        modelo_escolhido.clone(),
        win.clone(),
        on_done.clone(),
    );
    usar2.connect_clicked(move |_| {
        let Some(modelo) = modelo_escolhido.borrow().clone() else {
            return;
        };
        let pid = provedor_ativo.borrow().clone();
        if pid.is_empty() {
            return;
        }
        let tarefa = tarefas_vec
            .get(tarefa_row.selected() as usize)
            .map(|(id, _)| id.as_str())
            .unwrap_or("chat");
        let chave = TAREFAS
            .iter()
            .find(|(id, _, _)| *id == tarefa)
            .map(|(_, _, k)| *k)
            .unwrap_or("modelo_chat");
        let valor = referencia_nuvem(&pid, &modelo);
        conf::set(chave, &valor);
        restart_ai();
        win2.close();
        on_done(true);
    });

    win.set_content(Some(&root));
    win.present();
}

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    let dados: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(None));
    let grupo_provedores = adw::PreferencesGroup::new();
    grupo_provedores.set_title("Provedores");
    let linha_carga = adw::ActionRow::new();
    linha_carga.set_title("Carregando…");
    grupo_provedores.add(&linha_carga);

    // ---- Nuvem
    let nuvem_g = adw::PreferencesGroup::new();
    nuvem_g.set_title("Nuvem");
    nuvem_g.set_description(Some(
        "Desligado, nada sai do seu computador. Ligado, só as tarefas que você ligar a um provedor enviam texto para ele.",
    ));

    let nuvem_sw_row = adw::ActionRow::new();
    nuvem_sw_row.set_title("Permitir provedores na nuvem");
    nuvem_sw_row.set_subtitle(
        "Desligado, nada sai do seu computador. Ligado, só as tarefas que você ligar a um provedor enviam texto para ele.",
    );
    let nuvem_sw = gtk::Switch::new();
    nuvem_sw.set_active(conf::get_bool("nuvem", false));
    nuvem_sw.set_valign(gtk::Align::Center);
    nuvem_sw_row.add_suffix(&nuvem_sw);
    nuvem_sw_row.set_activatable_widget(Some(&nuvem_sw));
    nuvem_g.add(&nuvem_sw_row);

    let limite_row = adw::ActionRow::new();
    limite_row.set_title("Limite diário de pedidos");
    limite_row.set_subtitle("0 = sem limite");
    let limite = gtk::SpinButton::with_range(0., 10000., 50.);
    limite.set_value(
        conf::get("nuvem_limite_dia")
            .and_then(|s| s.parse().ok())
            .unwrap_or(500) as f64,
    );
    limite.set_valign(gtk::Align::Center);
    limite_row.add_suffix(&limite);
    limite_row.set_activatable_widget(Some(&limite));
    nuvem_g.add(&limite_row);

    let fallback_row = adw::ActionRow::new();
    fallback_row.set_title("Usar o modelo local se a nuvem falhar");
    let fallback_sw = gtk::Switch::new();
    fallback_sw.set_active(conf::get_bool("nuvem_fallback_local", true));
    fallback_sw.set_valign(gtk::Align::Center);
    fallback_row.add_suffix(&fallback_sw);
    fallback_row.set_activatable_widget(Some(&fallback_sw));
    nuvem_g.add(&fallback_row);

    let or_row = adw::ActionRow::new();
    or_row.set_title("OpenRouter: só provedores que não guardam meus dados");
    or_row.set_subtitle("Alguns modelos gratuitos podem sumir quando isso está ligado");
    let or_sw = gtk::Switch::new();
    or_sw.set_active(conf::get_bool("openrouter_negar_coleta", false));
    or_sw.set_valign(gtk::Align::Center);
    or_row.add_suffix(&or_sw);
    or_row.set_activatable_widget(Some(&or_sw));
    nuvem_g.add(&or_row);

    let uso_row = adw::ActionRow::new();
    uso_row.set_title("Uso de hoje");
    uso_row.set_subtitle("Carregando…");
    nuvem_g.add(&uso_row);

    let bloqueando = Rc::new(RefCell::new(false));
    {
        let sw = nuvem_sw.clone();
        let bloqueando = bloqueando.clone();
        nuvem_sw.connect_active_notify(move |s| {
            if *bloqueando.borrow() {
                return;
            }
            if s.is_active() {
                *bloqueando.borrow_mut() = true;
                s.set_active(false);
                *bloqueando.borrow_mut() = false;
                let sw2 = sw.clone();
                let parent = sw.root().and_downcast::<gtk::Window>();
                let bloqueando_ok = bloqueando.clone();
                let bloqueando_off = bloqueando.clone();
                let sw_cancel = sw.clone();
                consentir_nuvem(
                    parent.as_ref(),
                    Rc::new(move || {
                        *bloqueando_ok.borrow_mut() = true;
                        sw2.set_active(true);
                        *bloqueando_ok.borrow_mut() = false;
                    }),
                    Rc::new(move || {
                        *bloqueando_off.borrow_mut() = true;
                        sw_cancel.set_active(false);
                        *bloqueando_off.borrow_mut() = false;
                    }),
                );
            } else {
                conf::set("nuvem", "false");
            }
        });
    }
    limite.connect_value_changed(move |sp| {
        conf::set("nuvem_limite_dia", &format!("{}", sp.value() as i64));
    });
    fallback_sw.connect_active_notify(move |s| {
        conf::set(
            "nuvem_fallback_local",
            if s.is_active() { "true" } else { "false" },
        );
    });
    or_sw.connect_active_notify(move |s| {
        conf::set(
            "openrouter_negar_coleta",
            if s.is_active() { "true" } else { "false" },
        );
    });

    page.add(&nuvem_g);
    page.add(&grupo_provedores);

    // ---- Adicionar provedor
    let add_g = adw::PreferencesGroup::new();
    add_g.set_title("Adicionar provedor compatível com OpenAI");
    let nome_row = adw::EntryRow::new();
    nome_row.set_title("Nome");
    let url_row = adw::EntryRow::new();
    url_row.set_title("Endereço (https://… ou http://localhost…)");
    let chave_sw_row = adw::ActionRow::new();
    chave_sw_row.set_title("Precisa de chave");
    let chave_sw = gtk::Switch::new();
    chave_sw.set_active(true);
    chave_sw.set_valign(gtk::Align::Center);
    chave_sw_row.add_suffix(&chave_sw);
    chave_sw_row.set_activatable_widget(Some(&chave_sw));
    let add_btn_row = adw::ActionRow::new();
    add_btn_row.set_title(" ");
    let add_btn = gtk::Button::with_label("Adicionar");
    add_btn.add_css_class("suggested-action");
    add_btn.set_valign(gtk::Align::Center);
    add_btn_row.add_suffix(&add_btn);
    add_g.add(&nome_row);
    add_g.add(&url_row);
    add_g.add(&chave_sw_row);
    add_g.add(&add_btn_row);
    page.add(&add_g);

    let refresh_slot: SlotAtualizar = Rc::new(RefCell::new(None));
    let refresh: AtualizarLista = {
        let (dados, grupo, linha_carga, uso_row, refresh_slot) = (
            dados.clone(),
            grupo_provedores.clone(),
            linha_carga.clone(),
            uso_row.clone(),
            refresh_slot.clone(),
        );
        Rc::new(move || {
            run_async(&["--provedores"], {
                let (dados, grupo, linha_carga, uso_row, refresh_slot) = (
                    dados.clone(),
                    grupo.clone(),
                    linha_carga.clone(),
                    uso_row.clone(),
                    refresh_slot.clone(),
                );
                move |out| {
                    let v = parse_json_resposta(&out);
                    *dados.borrow_mut() = if v.is_null() { None } else { Some(v.clone()) };
                    if let Some(ref d) = *dados.borrow() {
                        uso_row.set_subtitle(&format_uso_hoje(&d["uso_hoje"]));
                    } else {
                        uso_row.set_subtitle("Não consegui carregar o uso");
                    }
                    limpar_grupo_provedores(&grupo);
                    linha_carga.set_visible(false);
                    if let Some(d) = dados.borrow().as_ref() {
                        if let Some(r) = refresh_slot.borrow().clone() {
                            preencher_provedores(&grupo, d, r);
                        }
                    } else if grupo.first_child().is_none() {
                        let err = adw::ActionRow::new();
                        err.set_title("Serviço indisponível");
                        err.set_subtitle(
                            "Não consegui falar com o clippit-correct. Verifique se o Clippit está instalado.",
                        );
                        grupo.add(&err);
                    }
                }
            });
        })
    };
    *refresh_slot.borrow_mut() = Some(refresh.clone());

    let refresh_add = refresh.clone();
    add_btn.connect_clicked({
        let (nome_row, url_row, chave_sw, refresh_add) = (
            nome_row.clone(),
            url_row.clone(),
            chave_sw.clone(),
            refresh_add.clone(),
        );
        move |_| {
            let body = json!({
                "nome": nome_row.text().to_string(),
                "base_url": url_row.text().to_string(),
                "protocolo": "openai",
                "precisa_chave": chave_sw.is_active(),
            });
            let (nome_row, url_row, refresh_add) =
                (nome_row.clone(), url_row.clone(), refresh_add.clone());
            run_async_stdin(&["--provedor-adicionar"], &body.to_string(), move |out| {
                let v = parse_json_resposta(&out);
                if v["ok"].as_bool() == Some(true) {
                    nome_row.set_text("");
                    url_row.set_text("");
                    refresh_add();
                }
            });
        }
    });

    {
        let refresh = refresh.clone();
        // refresh precisa estar definido antes — fix circular ref: call load at end
        refresh();
    }

    page.upcast()
}

fn limpar_grupo_provedores(grupo: &adw::PreferencesGroup) {
    while let Some(c) = grupo.first_child() {
        grupo.remove(&c);
    }
}

fn preencher_provedores(grupo: &adw::PreferencesGroup, dados: &Value, refresh: AtualizarLista) {
    limpar_grupo_provedores(grupo);
    for p in dados["provedores"].as_array().into_iter().flatten() {
        let exp = adw::ExpanderRow::new();
        let nome = p["nome"]
            .as_str()
            .unwrap_or(p["id"].as_str().unwrap_or("Provedor"));
        exp.set_title(nome);
        let mut sub = subtitulo_estado_provedor(p);
        if p["experimental"].as_bool() == Some(true) {
            sub.push_str(" · Experimental");
        }
        sub.push_str(&format!(" · {}", selo_localidade(p)));
        exp.set_subtitle(&sub);

        if let Some(desc) = p["descricao"].as_str() {
            if !desc.is_empty() {
                let d = adw::ActionRow::new();
                d.set_title("Sobre");
                d.set_subtitle(desc);
                exp.add_row(&d);
            }
        }
        if let Some(av) = p["aviso"].as_str() {
            if !av.is_empty() {
                let a = adw::ActionRow::new();
                a.set_title("Aviso");
                a.set_subtitle(av);
                exp.add_row(&a);
            }
        }

        let id = p["id"].as_str().unwrap_or("").to_string();
        let cli = p.get("cli").is_some_and(|c| !c.is_null());

        if cli {
            let inst = adw::ActionRow::new();
            inst.set_title("Instalado");
            inst.set_subtitle(if p["cli"]["instalado"].as_bool() == Some(true) {
                "sim"
            } else {
                "não"
            });
            exp.add_row(&inst);
            let log = adw::ActionRow::new();
            log.set_title("Login");
            log.set_subtitle(if p["cli"]["logado"].as_bool() == Some(true) {
                "sim"
            } else {
                "não"
            });
            exp.add_row(&log);
        } else if p["precisa_chave"].as_bool() == Some(true) {
            let chave = adw::PasswordEntryRow::new();
            chave.set_title("Chave de API");
            chave.set_show_apply_button(true);
            let pid = id.clone();
            let refresh2 = refresh.clone();
            chave.connect_apply(move |row| {
                let texto = row.text().to_string();
                if texto.is_empty() {
                    return;
                }
                salvar_chave(row, &pid, &texto, false, refresh2.clone());
                row.set_text("");
            });
            exp.add_row(&chave);

            let test_row = adw::ActionRow::new();
            test_row.set_title("Testar conexão");
            let test_btn = gtk::Button::with_label("Testar");
            test_btn.add_css_class("clip-btn");
            test_btn.set_valign(gtk::Align::Center);
            let pid = id.clone();
            let test_row2 = test_row.clone();
            test_btn.connect_clicked(move |_| {
                test_row2.set_subtitle("Testando…");
                let test_row3 = test_row2.clone();
                run_async(&["--provedor-testar", &pid], move |out| {
                    let v = parse_json_resposta(&out);
                    let msg = v["mensagem"]
                        .as_str()
                        .or_else(|| v["erro"].as_str())
                        .unwrap_or("Sem resposta");
                    test_row3.set_subtitle(msg);
                });
            });
            test_row.add_suffix(&test_btn);
            exp.add_row(&test_row);

            let rm = adw::ActionRow::new();
            rm.set_title("Remover chave");
            let rm_btn = gtk::Button::with_label("Remover");
            rm_btn.add_css_class("clip-btn");
            let pid = id.clone();
            let refresh2 = refresh.clone();
            rm_btn.connect_clicked(move |_| {
                let r = refresh2.clone();
                run_async(&["--chave-apagar", &pid], move |_| r());
            });
            rm.add_suffix(&rm_btn);
            exp.add_row(&rm);

            if let Some(url) = p["chave_url"].as_str() {
                if !url.is_empty() {
                    let link = adw::ActionRow::new();
                    link.set_title("Criar chave");
                    let lb = gtk::LinkButton::with_label(url, "Abrir no navegador");
                    lb.set_valign(gtk::Align::Center);
                    link.add_suffix(&lb);
                    exp.add_row(&link);
                }
            }
        }

        if p["oauth"].as_bool() == Some(true) {
            let oauth_row = adw::ActionRow::new();
            oauth_row.set_title(&format!("Entrar com {}", nome));
            let ob = gtk::Button::with_label("Entrar");
            ob.add_css_class("clip-btn");
            let pid = id.clone();
            let refresh2 = refresh.clone();
            let oauth_row2 = oauth_row.clone();
            let codigo_row = adw::EntryRow::new();
            codigo_row.set_title("Cole o código da página");
            codigo_row.set_visible(false);
            exp.add_row(&codigo_row);
            let pid_codigo = id.clone();
            let refresh_codigo = refresh.clone();
            codigo_row.connect_apply(move |row| {
                let codigo = row.text().to_string();
                if codigo.is_empty() {
                    return;
                }
                let r = refresh_codigo.clone();
                stream(
                    &["--provedor-entrar", &pid_codigo, "--codigo", &codigo],
                    |_| {},
                    move |_| r(),
                );
            });
            ob.connect_clicked(move |_| {
                oauth_row2.set_subtitle("Conectando…");
                let refs = ["--provedor-entrar", pid.as_str()];
                let (oauth_row3, codigo_row2, refresh3) =
                    (oauth_row2.clone(), codigo_row.clone(), refresh2.clone());
                stream(
                    refs.as_slice(),
                    move |line| {
                        let v = parse_json_resposta(line);
                        match v["estado"].as_str() {
                            Some("navegador") => {
                                if let Some(url) = v["url"].as_str() {
                                    oauth_row3.set_subtitle(&format!("Abra: {url}"));
                                }
                            }
                            Some("aguardando") => {
                                oauth_row3.set_subtitle("Aguardando no navegador…")
                            }
                            Some("colar_codigo") => {
                                codigo_row2.set_visible(true);
                                if let Some(url) = v["url"].as_str() {
                                    oauth_row3.set_subtitle(&format!("Cole o código de: {url}"));
                                }
                            }
                            Some("ok") => {
                                oauth_row3.set_subtitle("Pronto");
                                refresh3();
                            }
                            Some("erro") => {
                                oauth_row3.set_subtitle(v["erro"].as_str().unwrap_or("Erro"));
                            }
                            _ => {}
                        }
                    },
                    |_| {},
                );
            });
            oauth_row.add_suffix(&ob);
            exp.add_row(&oauth_row);
        }

        let rapido = p["capacidades"]["rapido"].as_bool() != Some(false);
        let esc = adw::ActionRow::new();
        esc.set_title("Escolher modelos…");
        let esc_btn = gtk::Button::with_label("Abrir");
        esc_btn.add_css_class("clip-btn");
        let pid = id.clone();
        esc_btn.connect_clicked(move |b| {
            let parent = b.root().and_downcast::<gtk::Window>();
            escolher_modelo_nuvem(parent, Some(&pid), None, rapido, Rc::new(|_| {}));
        });
        esc.add_suffix(&esc_btn);
        exp.add_row(&esc);

        if p["personalizado"].as_bool() == Some(true) {
            let rem = adw::ActionRow::new();
            rem.set_title("Remover provedor");
            let rb = gtk::Button::with_label("Remover");
            rb.add_css_class("destructive-action");
            let pid = id.clone();
            let refresh2 = refresh.clone();
            rb.connect_clicked(move |_| {
                let r = refresh2.clone();
                run_async(&["--provedor-remover", &pid], move |_| r());
            });
            rem.add_suffix(&rb);
            exp.add_row(&rem);
        }

        let _ = provedor_pronto(p);
        grupo.add(&exp);
    }
    for av in dados["avisos"].as_array().into_iter().flatten() {
        if let Some(t) = av.as_str() {
            let row = adw::ActionRow::new();
            row.set_title("Aviso");
            row.set_subtitle(t);
            grupo.add(&row);
        }
    }
}

fn salvar_chave(
    widget: &impl IsA<gtk::Widget>,
    id: &str,
    chave: &str,
    arquivo: bool,
    refresh: AtualizarLista,
) {
    let mut args = vec!["--chave-salvar", id];
    let arquivo_flag;
    if arquivo {
        arquivo_flag = "--arquivo".to_string();
        args.push(&arquivo_flag);
    }
    let chave_owned = chave.to_string();
    run_async_stdin(&args, chave, {
        let widget = widget.clone();
        let id = id.to_string();
        let chave_owned = chave_owned.clone();
        move |out| {
            let v = parse_json_resposta(&out);
            if v["ok"].as_bool() == Some(true) {
                refresh();
                return;
            }
            if v["codigo"].as_str() == Some("sem_keyring") && !arquivo {
                let parent = widget.root().and_downcast::<gtk::Window>();
                let dialog = adw::MessageDialog::new(
                    parent.as_ref(),
                    Some("Guardar chave em arquivo?"),
                    Some(
                        "O chaveiro do sistema não está disponível. Posso guardar em um arquivo só seu, com permissão restrita.",
                    ),
                );
                dialog.add_response("nao", "Cancelar");
                dialog.add_response("sim", "Guardar em arquivo");
                let id2 = id.clone();
                let chave2 = chave_owned.clone();
                let refresh2 = refresh.clone();
                let w2 = widget.clone();
                dialog.connect_response(None, move |d, resp| {
                    if resp == "sim" {
                        salvar_chave(&w2, &id2, &chave2, true, refresh2.clone());
                    }
                    d.close();
                });
                dialog.present();
            }
        }
    });
}
