//! Cenas extras do QA visual (seletor de apps e busca no guia).

use super::apps::{filtrar, imagem_do_app, AppInstalado};
use crate::ui::kit::nav::{self, Destino};
use crate::ui::qa_visual::{bombear, salvar};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

fn apps_fixture() -> Vec<AppInstalado> {
    vec![
        AppInstalado {
            id: "firefox".into(),
            nome: "Firefox".into(),
            icone: None,
            classe: None,
        },
        AppInstalado {
            id: "org.gnome.Nautilus".into(),
            nome: "Arquivos".into(),
            icone: None,
            classe: None,
        },
        AppInstalado {
            id: "org.gnome.Terminal".into(),
            nome: "Terminal".into(),
            icone: None,
            classe: None,
        },
        AppInstalado {
            id: "cursor".into(),
            nome: "Cursor".into(),
            icone: None,
            classe: None,
        },
        AppInstalado {
            id: "discord".into(),
            nome: "Discord".into(),
            icone: None,
            classe: None,
        },
        AppInstalado {
            id: "slack".into(),
            nome: "Slack".into(),
            icone: None,
            classe: None,
        },
    ]
}

fn gravar_com_repeticao(janela: &adw::Window, caminho: &str) {
    let mut gravou = salvar(janela, caminho);
    for _ in 0..4 {
        if gravou {
            break;
        }
        bombear(600);
        gravou = salvar(janela, caminho);
    }
    assert!(gravou, "não desenhou {caminho}");
}

fn desenhar_seletor_apps(pasta: &str, prefixo: &str, largura: i32, altura: i32) {
    let win = adw::Window::new();
    win.set_title(Some(&t!("dash.escrita.apps.seletor_titulo")));
    win.set_default_width(largura);
    win.set_default_height(altura);
    win.add_css_class("clippit-dashboard");

    let busca = gtk::SearchEntry::new();
    busca.set_placeholder_text(Some(&t!("dash.escrita.apps.seletor_busca")));
    busca.set_margin_start(16);
    busca.set_margin_end(16);
    busca.set_margin_top(8);
    busca.set_margin_bottom(8);

    let lista = gtk::ListBox::new();
    lista.set_selection_mode(gtk::SelectionMode::None);
    lista.add_css_class("boxed-list");
    lista.set_margin_start(16);
    lista.set_margin_end(16);
    lista.set_margin_bottom(16);

    let apps = apps_fixture();
    let chaves: Rc<Vec<(String, String)>> = Rc::new(
        apps.iter()
            .map(|a| (a.nome.clone(), a.id.clone()))
            .collect(),
    );
    let visiveis: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new((0..apps.len()).collect()));

    for app in &apps {
        let row = adw::ActionRow::new();
        row.set_title(&gtk::glib::markup_escape_text(&app.nome));
        row.set_subtitle(&gtk::glib::markup_escape_text(&app.id));
        row.add_prefix(&imagem_do_app(Some(app)));
        let marca = gtk::Image::from_icon_name("object-select-symbolic");
        marca.set_opacity(if app.id == "firefox" { 1.0 } else { 0.0 });
        row.add_suffix(&marca);
        row.set_activatable(false);
        lista.append(&row);
    }

    lista.set_filter_func({
        let visiveis = visiveis.clone();
        move |row| visiveis.borrow().contains(&(row.index() as usize))
    });
    busca.connect_search_changed({
        let (lista, visiveis, chaves) = (lista.clone(), visiveis.clone(), chaves.clone());
        move |b| {
            *visiveis.borrow_mut() = filtrar(&chaves, &b.text());
            lista.invalidate_filter();
        }
    });

    let rolagem = gtk::ScrolledWindow::new();
    rolagem.set_vexpand(true);
    rolagem.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    rolagem.set_child(Some(&lista));

    let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
    raiz.append(&adw::HeaderBar::new());
    raiz.append(&busca);
    raiz.append(&rolagem);
    win.set_content(Some(&raiz));
    win.present();
    bombear(800);

    let arquivo = format!("{pasta}/{prefixo}-escrita-apps-seletor.png");
    gravar_com_repeticao(&win, &arquivo);
    win.close();
    bombear(200);
}

fn achar_busca(w: &gtk::Widget) -> Option<gtk::SearchEntry> {
    if let Some(e) = w.downcast_ref::<gtk::SearchEntry>() {
        return Some(e.clone());
    }
    let mut filho = w.first_child();
    while let Some(f) = filho {
        if let Some(e) = achar_busca(&f) {
            return Some(e);
        }
        filho = f.next_sibling();
    }
    None
}

fn desenhar_guia_busca(janela: &adw::Window, pasta: &str, prefixo: &str) {
    nav::ir_para(Destino::LancadorGuia);
    bombear(900);
    let Some(busca) = achar_busca(janela.upcast_ref()) else {
        eprintln!("qa_visual: busca do guia não encontrada");
        return;
    };
    busca.set_text("corretor");
    bombear(400);
    let arquivo = format!("{pasta}/{prefixo}-lancador-guia-busca.png");
    gravar_com_repeticao(janela, &arquivo);
    // O card da captura de tela, aberto pela busca (só ele cita o comando `clippit-captura`, nos dois idiomas): os
    // cinco passos, com a tecla trocada pela de verdade, têm de caber sem cortar.
    busca.set_text("clippit-captura");
    bombear(400);
    let arquivo = format!("{pasta}/{prefixo}-lancador-guia-captura.png");
    gravar_com_repeticao(janela, &arquivo);
    busca.set_text("zzz-sem-resultado");
    bombear(400);
    let arquivo = format!("{pasta}/{prefixo}-lancador-guia-vazio.png");
    gravar_com_repeticao(janela, &arquivo);
    busca.set_text("");
    bombear(200);
}

/// Desenha cenas extras das páginas do Dev C (chamado no fim do `qa_visual` do painel).
pub(crate) fn desenhar(
    janela: &adw::Window,
    pasta: &str,
    prefixo: &str,
    largura: i32,
    altura: i32,
) {
    desenhar_seletor_apps(pasta, prefixo, largura, altura);
    desenhar_guia_busca(janela, pasta, prefixo);
}
