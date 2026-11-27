//! Seletor de modelos de um provedor: busca, filtros e a tarefa que vai usar o modelo.

use super::apresentacao::titulo_provedor;
use super::dialogos::consentir_nuvem;
use super::SEM_RESPOSTA;
use crate::ui::backend::{restart_ai, run_async};
use crate::ui::conf;
use crate::ui::ia_ref::{
    argv_provedor_modelos, parse_json_resposta, referencia_nuvem, status_lista_modelos,
    subtitulo_modelo_lista, MAXIMO_NA_LISTA, TAREFAS,
};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Abre o seletor de modelos do provedor que o JSON de `--provedores` descreve, a partir de um botão da
/// página. O que o provedor faz de rápido e se fala com a internet vem do próprio JSON.
pub(super) fn escolher_do_provedor(origem: &impl IsA<gtk::Widget>, p: &Value) {
    let parent = origem.root().and_downcast::<gtk::Window>();
    escolher(
        parent,
        p["id"].as_str(),
        Some(&titulo_provedor(p)),
        None,
        p["capacidades"]["rapido"].as_bool() != Some(false),
        p["nuvem"].as_bool() != Some(false),
        Rc::new(|_| {}),
    );
}

/// Abre o seletor de modelos de um provedor (reutilizado pela página Modelos).
///
/// `exige_nuvem`: o provedor fala com a internet, então com a nuvem desligada o consentimento vem
/// antes. Provedor local (Ollama, LM Studio, um servidor da casa) abre direto: escolher o modelo dele
/// não pode depender de ligar a nuvem para todos os outros.
pub fn escolher_modelo_nuvem(
    parent: Option<gtk::Window>,
    provedor_id: Option<&str>,
    tarefa_id: Option<&str>,
    oferecer_corretor: bool,
    exige_nuvem: bool,
    on_done: Rc<dyn Fn(bool)>,
) {
    escolher(
        parent,
        provedor_id,
        None,
        tarefa_id,
        oferecer_corretor,
        exige_nuvem,
        on_done,
    );
}

/// `titulo`: como o provedor se chama para a pessoa (sem ele, a janela mostra o id).
fn escolher(
    parent: Option<gtk::Window>,
    provedor_id: Option<&str>,
    titulo: Option<&str>,
    tarefa_id: Option<&str>,
    oferecer_corretor: bool,
    exige_nuvem: bool,
    on_done: Rc<dyn Fn(bool)>,
) {
    let precisa_consentir = exige_nuvem && !conf::get_bool("nuvem", false);
    let prov = provedor_id.map(str::to_string);
    let titulo = titulo.map(str::to_string);
    let tarefa = tarefa_id.map(str::to_string);
    let parent2 = parent.clone();
    let on_done_abrir = on_done.clone();
    let abrir: Rc<dyn Fn()> = Rc::new(move || {
        abrir_seletor_modelos(
            parent2.clone(),
            prov.as_deref(),
            titulo.as_deref(),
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
    titulo: Option<&str>,
    tarefa_inicial: Option<&str>,
    oferecer_corretor: bool,
    on_done: Rc<dyn Fn(bool)>,
) {
    let titulo_prov = titulo.or(provedor_id).unwrap_or("escolha o provedor");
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
    // Sem tarefa de origem, começa pelo chat: o corretor manda tudo o que você digita ao provedor,
    // e isso só deve acontecer se a pessoa escolher.
    let posicao = |alvo: &str| tarefas_disp.iter().position(|(id, _)| *id == alvo);
    let sel = tarefa_inicial
        .and_then(posicao)
        .or_else(|| posicao("chat"))
        .unwrap_or(0) as u32;
    tarefa_row.set_selected(sel);
    rodape.add(&tarefa_row);

    let usar = gtk::Button::with_label("Usar este modelo");
    usar.add_css_class("clip-primary");
    usar.set_margin_start(12);
    usar.set_margin_end(12);
    usar.set_margin_top(8);
    usar.set_margin_bottom(12);
    usar.set_sensitive(false);
    page.append(&rodape);
    page.append(&usar);

    let modelo_escolhido: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    // O id de cada linha da lista, na mesma ordem das linhas (a seleção devolve só a posição).
    let ids_modelos: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    // Cada busca ganha um número: a resposta de uma busca antiga não pode entrar na lista da nova.
    let geracao: Rc<Cell<u32>> = Rc::new(Cell::new(0));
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
            ids_modelos,
            geracao,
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
            ids_modelos.clone(),
            geracao.clone(),
        );
        Rc::new(move || {
            let pid = provedor_ativo.borrow().clone();
            if pid.is_empty() {
                return;
            }
            usar.set_sensitive(false);
            *modelo_escolhido.borrow_mut() = None;
            ids_modelos.borrow_mut().clear();
            while let Some(c) = lista.first_child() {
                lista.remove(&c);
            }
            geracao.set(geracao.get().wrapping_add(1));
            let minha = geracao.get();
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
            let (lista, status, ids_modelos, geracao) = (
                lista.clone(),
                status.clone(),
                ids_modelos.clone(),
                geracao.clone(),
            );
            run_async(&refs, move |out| {
                if geracao.get() != minha {
                    return;
                }
                let v = parse_json_resposta(&out);
                if v.is_null() {
                    status.set_text(SEM_RESPOSTA);
                    return;
                }
                status.set_text(&status_lista_modelos(&v));
                for m in v["modelos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(MAXIMO_NA_LISTA)
                {
                    let mid = m["id"].as_str().unwrap_or("");
                    let row = adw::ActionRow::new();
                    row.set_title(m["nome"].as_str().unwrap_or(mid));
                    row.set_subtitle(&subtitulo_modelo_lista(m));
                    lista.append(&row);
                    ids_modelos.borrow_mut().push(mid.to_string());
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

    // Só a última tecla dentro de 400 ms dispara a busca (sem tirar fonte do GLib: tirar uma que já
    // rodou é um erro do GLib).
    let digitacao: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let agenda_busca = {
        let (carregar, digitacao) = (carregar.clone(), digitacao.clone());
        move || {
            digitacao.set(digitacao.get().wrapping_add(1));
            let minha = digitacao.get();
            let (carregar, digitacao) = (carregar.clone(), digitacao.clone());
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                if digitacao.get() == minha {
                    carregar();
                }
            });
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

    let (sel_modelo, usar_sel, ids_sel) =
        (modelo_escolhido.clone(), usar.clone(), ids_modelos.clone());
    lista.connect_row_selected(move |_, row| {
        let id = row
            .and_then(|r| usize::try_from(r.index()).ok())
            .and_then(|i| ids_sel.borrow().get(i).cloned())
            .filter(|id| !id.is_empty());
        if let Some(id) = id {
            *sel_modelo.borrow_mut() = Some(id);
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
