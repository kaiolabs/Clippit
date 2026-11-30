//! Página Regras ao copiar (contrato C11).

use adw::prelude::*;
use clippit_core::rules::MotorRegras;
use clippit_core::rules::{
    aplicar, arquivo_regras_path, carregar_de_string, gravar_arquivo, ler_arquivo,
    sugestoes_desligadas, ArquivoRegras, EntradaCopia, FazerToml, QuandoToml, RegraToml,
};
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn path_regras() -> PathBuf {
    arquivo_regras_path()
}

fn carregar() -> ArquivoRegras {
    let p = path_regras();
    if p.exists() {
        ler_arquivo(&p).unwrap_or_default()
    } else {
        ArquivoRegras::default()
    }
}

fn salvar(arq: &ArquivoRegras) -> Result<(), String> {
    for regra in &arq.regra {
        for item in &regra.fazer {
            if let FazerToml::Nome(n) = item {
                if n.eq_ignore_ascii_case("substituir") && !regra.de.is_empty() {
                    let (_, avisos) = MotorRegras::from_arquivo(ArquivoRegras {
                        regra: vec![regra.clone()],
                    });
                    if !avisos.is_empty() {
                        return Err(avisos.join("; "));
                    }
                }
            }
        }
        if !regra.quando.regex.is_empty() {
            let (_, avisos) = MotorRegras::from_arquivo(ArquivoRegras {
                regra: vec![regra.clone()],
            });
            if !avisos.is_empty() {
                return Err(avisos.join("; "));
            }
        }
    }
    gravar_arquivo(&path_regras(), arq).map_err(|e| e.to_string())
}

pub fn create_page() -> gtk::Widget {
    let arq = Rc::new(RefCell::new(carregar()));
    let page = adw::PreferencesPage::new();

    let intro = adw::PreferencesGroup::new();
    intro.set_title("Regras ao copiar");
    intro.set_description(Some(
        "Transforme ou bloqueie o que entra no histórico quando você copia algo.",
    ));
    let err_lbl = gtk::Label::new(None);
    err_lbl.add_css_class("error");
    err_lbl.set_wrap(true);
    err_lbl.set_visible(false);
    intro.add(&err_lbl);
    page.add(&intro);

    let lista_grp = adw::PreferencesGroup::new();
    lista_grp.set_title("Regras");
    let lista = gtk::ListBox::new();
    lista.add_css_class("boxed-list");
    lista.set_selection_mode(gtk::SelectionMode::None);
    lista_grp.add(&lista);
    page.add(&lista_grp);

    fn atualizar_lista(lista: &gtk::ListBox, arq: &ArquivoRegras, err: &gtk::Label) {
        while let Some(row) = lista.row_at_index(0) {
            lista.remove(&row);
        }
        err.set_visible(false);
        for (i, regra) in arq.regra.iter().enumerate() {
            let row = adw::ActionRow::new();
            row.set_title(&regra.nome);
            let sub = if regra.ativa { "Ativa" } else { "Desligada" };
            row.set_subtitle(sub);
            let sw = gtk::Switch::new();
            sw.set_active(regra.ativa);
            sw.set_valign(gtk::Align::Center);
            row.add_suffix(&sw);
            let del = gtk::Button::from_icon_name("user-trash-symbolic");
            del.set_valign(gtk::Align::Center);
            row.add_suffix(&del);
            let up = gtk::Button::from_icon_name("go-up-symbolic");
            up.set_visible(i > 0);
            row.add_suffix(&up);
            let down = gtk::Button::from_icon_name("go-down-symbolic");
            down.set_visible(i + 1 < arq.regra.len());
            row.add_suffix(&down);
            let edit = gtk::Button::from_icon_name("document-edit-symbolic");
            row.add_suffix(&edit);
            lista.append(&row);
        }
    }

    atualizar_lista(&lista, &arq.borrow(), &err_lbl);

    let barra = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let btn_nova = gtk::Button::with_label("Nova regra");
    let btn_sug = gtk::Button::with_label("Sugestões");
    let btn_test = gtk::Button::with_label("Testar…");
    barra.append(&btn_nova);
    barra.append(&btn_sug);
    barra.append(&btn_test);
    intro.add(&barra);

    let arq_btn = arq.clone();
    let lista_btn = lista.clone();
    let err_btn = err_lbl.clone();
    btn_nova.connect_clicked(move |_| {
        let mut a = arq_btn.borrow_mut();
        a.regra.push(RegraToml {
            nome: "Nova regra".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![FazerToml::Nome("aparar".into())],
            de: String::new(),
            para: String::new(),
        });
        if let Err(e) = salvar(&a) {
            err_btn.set_text(&e);
            err_btn.set_visible(true);
        }
        atualizar_lista(&lista_btn, &a, &err_btn);
    });

    let arq_sug = arq.clone();
    let lista_sug = lista.clone();
    let err_sug = err_lbl.clone();
    btn_sug.connect_clicked(move |_| {
        let mut a = arq_sug.borrow_mut();
        let sug = sugestoes_desligadas();
        for r in sug.regra {
            if !a.regra.iter().any(|x| x.nome == r.nome) {
                a.regra.push(r);
            }
        }
        if let Err(e) = salvar(&a) {
            err_sug.set_text(&e);
            err_sug.set_visible(true);
        }
        atualizar_lista(&lista_sug, &a, &err_sug);
    });

    btn_test.connect_clicked(move |_| {
        let dlg = adw::MessageDialog::new(
            None::<&gtk::Window>,
            Some("Testar regras"),
            Some("Cole um texto e escolha um app de origem."),
        );
        dlg.add_response("close", "Fechar");
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let entrada = gtk::TextView::new();
        entrada.set_height_request(120);
        let app = gtk::Entry::new();
        app.set_placeholder_text(Some("app_id ou wm_class (ex.: firefox)"));
        let res = gtk::Label::new(None);
        res.set_wrap(true);
        res.set_selectable(true);
        box_.append(&entrada);
        box_.append(&app);
        box_.append(&res);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_child(Some(&box_));
        dlg.set_extra_child(Some(&scroll));
        dlg.connect_response(None, move |d, _| {
            d.close();
        });
        let b_run = gtk::Button::with_label("Rodar teste");
        box_.append(&b_run);
        let res_c = res.clone();
        b_run.connect_clicked(move |_| {
            let buf = entrada.buffer();
            let (start, end) = buf.bounds();
            let texto = buf.text(&start, &end, true).to_string();
            let app_t = app.text().to_string();
            let raw = std::fs::read_to_string(path_regras()).unwrap_or_default();
            let (motor, _) = carregar_de_string(&raw);
            let r = aplicar(
                &motor,
                EntradaCopia {
                    texto: &texto,
                    app_id: &app_t,
                    wm_class: &app_t,
                },
            );
            if r.ignorar {
                res_c.set_text(&format!(
                    "Regras: {}\nResultado: seria ignorado",
                    r.regras_aplicadas.join(", ")
                ));
            } else {
                res_c.set_text(&format!(
                    "Regras: {}\nResultado:\n{}",
                    r.regras_aplicadas.join(", "),
                    r.texto_final
                ));
            }
        });
        dlg.present();
    });

    page.upcast()
}
