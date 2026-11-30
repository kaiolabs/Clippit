mod agentes_externos;
mod assistente;
mod atalhos;
mod backend;
mod cofre;
mod conf;
mod corretor;
mod corretor_conf;
mod documentos;
mod esforco;
mod funcionalidades;
mod general;
mod hotkeys;
mod ia_ref;
mod modelos;
mod privacy;
mod provedores;
mod regras;
mod regras_form;
pub mod style;

use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

/// A janela que está por cima de `widget`: a dele ou, se ela tem outra aberta por cima (o seletor de modelo, por
/// exemplo), a última da fila. Um aviso preso à janela de baixo abriria escondido atrás da de cima, e a de cima
/// ficaria travada esperando por ele.
pub(crate) fn janela_de_cima(widget: &impl IsA<gtk::Widget>) -> Option<gtk::Window> {
    let mut atual = widget.root().and_downcast::<gtk::Window>()?;
    loop {
        let filha = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| *w != atual && w.is_visible() && w.transient_for().as_ref() == Some(&atual));
        match filha {
            Some(f) => atual = f,
            None => return Some(atual),
        }
    }
}

/// A largura máxima do conteúdo de uma página. O `AdwPreferencesPage` limita a 600 px, e numa janela larga isso
/// deixa faixas vazias dos dois lados e espreme as linhas (nomes de modelo cortados, botões amontoados).
const LARGURA_MAXIMA_PAGINA: i32 = 1100;

/// Alarga o `AdwClamp` interno da página (o único jeito: a biblioteca não expõe a medida).
fn alargar_pagina(widget: &gtk::Widget) {
    fn procurar(w: &gtk::Widget) -> Option<adw::Clamp> {
        if let Some(c) = w.downcast_ref::<adw::Clamp>() {
            return Some(c.clone());
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            if let Some(c) = procurar(&f) {
                return Some(c);
            }
            filho = f.next_sibling();
        }
        None
    }
    if let Some(clamp) = procurar(widget) {
        clamp.set_maximum_size(LARGURA_MAXIMA_PAGINA);
        clamp.set_tightening_threshold(LARGURA_MAXIMA_PAGINA * 3 / 4);
    }
}

pub fn create_content() -> gtk::Widget {
    // Create header bar with window controls
    let header = adw::HeaderBar::new();
    header.set_show_end_title_buttons(true);
    header.set_show_start_title_buttons(true);

    let title = adw::WindowTitle::new(&t!("dashboard.title"), &t!("dashboard.subtitle"));
    header.set_title_widget(Some(&title));

    // Create navigation sidebar
    let sidebar = gtk::ListBox::new();
    sidebar.add_css_class("navigation-sidebar");
    sidebar.add_css_class("clip-sidebar");
    sidebar.set_width_request(210);

    type Pagina = (&'static str, &'static str, fn() -> gtk::Widget);
    // Uma tabela evita desencontro entre rótulo da barra e página no stack.
    let paginas: &[Pagina] = &[
        ("Geral", "preferences-system-symbolic", general::create_page),
        (
            "Privacidade",
            "security-high-symbolic",
            privacy::create_page,
        ),
        (
            "Funcionalidades",
            "view-app-grid-symbolic",
            funcionalidades::create_page,
        ),
        ("Modelos de IA", "starred-symbolic", modelos::create_page),
        (
            "Provedores de IA",
            "network-server-symbolic",
            provedores::create_page,
        ),
        (
            "Corretor",
            "tools-check-spelling-symbolic",
            corretor::create_page,
        ),
        (
            "Assistente",
            "mail-reply-sender-symbolic",
            assistente::create_page,
        ),
        (
            "Documentos",
            "folder-documents-symbolic",
            documentos::create_page,
        ),
        (
            "Agentes externos",
            "applications-engineering-symbolic",
            agentes_externos::create_page,
        ),
        ("Cofre", "system-lock-symbolic", cofre::create_page),
        ("Regras", "system-run-symbolic", regras::create_page),
        ("Atalhos", "input-keyboard-symbolic", hotkeys::create_page),
    ];

    for (label, icon, _) in paginas {
        let row = gtk::ListBoxRow::new();
        let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        hbox.set_margin_start(10);
        hbox.set_margin_end(10);
        hbox.set_margin_top(9);
        hbox.set_margin_bottom(9);

        let icon_widget = gtk::Image::from_icon_name(icon);
        let label_widget = gtk::Label::new(Some(label));
        label_widget.set_halign(gtk::Align::Start);

        hbox.append(&icon_widget);
        hbox.append(&label_widget);
        row.set_child(Some(&hbox));

        sidebar.append(&row);
    }

    // Create stack for pages
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::None);
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    for (i, (_, _, build)) in paginas.iter().enumerate() {
        let pagina = build();
        alargar_pagina(&pagina);
        stack.add_named(&pagina, Some(&i.to_string()));
    }

    // Connect sidebar selection to stack
    let stack_clone = stack.clone();
    sidebar.connect_row_selected(move |_, row| {
        if let Some(row) = row {
            let index = row.index();
            stack_clone.set_visible_child_name(&index.to_string());
        }
    });

    // Select first item by default
    sidebar.select_row(sidebar.row_at_index(0).as_ref());

    // Create main horizontal split
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&sidebar));
    paned.set_end_child(Some(&stack));
    paned.set_position(210);
    paned.set_shrink_start_child(false);
    paned.set_resize_start_child(false);

    // Create main container
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    main_box.append(&header);
    main_box.append(&paned);

    main_box.upcast()
}
