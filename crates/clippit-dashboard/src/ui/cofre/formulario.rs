//! Janelas modais do cofre (libadwaita): campos de senha são limpos em qualquer fechamento.

use crate::ui::janela_de_cima;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

type LinhasSenha = Rc<RefCell<Vec<adw::PasswordEntryRow>>>;
type ValidarSenhas = Rc<dyn Fn(&[String], &gtk::Label) -> bool>;
type ValidarFormulario = Rc<dyn Fn(&LinhasSenha, &gtk::Label) -> bool>;

fn limpar_linhas(linhas: &LinhasSenha) {
    for row in linhas.borrow().iter() {
        row.set_text("");
    }
}

fn textos(linhas: &LinhasSenha) -> Vec<String> {
    linhas
        .borrow()
        .iter()
        .map(|r| r.text().to_string())
        .collect()
}

fn janela_base(
    origem: &impl IsA<gtk::Widget>,
    titulo: &str,
    verbo: &str,
) -> (
    adw::Window,
    gtk::Button,
    gtk::Button,
    gtk::Label,
    gtk::Box,
    LinhasSenha,
) {
    let pai = janela_de_cima(origem);
    let win = adw::Window::builder()
        .modal(true)
        .title(titulo)
        .default_width(480)
        .default_height(400)
        .resizable(true)
        .build();
    if let Some(ref p) = pai {
        win.set_transient_for(Some(p));
    }
    win.add_css_class("clippit-dashboard");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let cancel = gtk::Button::with_label(&t!("dash.cofre.cancel"));
    header.pack_start(&cancel);
    let salvar = gtk::Button::with_label(verbo);
    salvar.add_css_class("suggested-action");
    salvar.set_sensitive(false);
    header.pack_end(&salvar);
    toolbar.add_top_bar(&header);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.set_margin_top(6);
    body.set_margin_bottom(12);
    body.set_margin_start(18);
    body.set_margin_end(18);
    let err = gtk::Label::new(None);
    err.set_wrap(true);
    err.add_css_class("error");
    err.set_visible(false);
    err.set_xalign(0.0);
    body.append(&err);
    let conteudo = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&conteudo);
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&body)
        .build();
    toolbar.set_content(Some(&scroll));
    win.set_content(Some(&toolbar));

    let linhas_senha: LinhasSenha = Rc::new(RefCell::new(Vec::new()));
    let linhas_fechar = linhas_senha.clone();
    let win_cancel = win.clone();
    cancel.connect_clicked(move |_| {
        limpar_linhas(&linhas_fechar);
        win_cancel.close();
    });
    let linhas_close = linhas_senha.clone();
    win.connect_close_request(move |_| {
        limpar_linhas(&linhas_close);
        gtk::glib::Propagation::Proceed
    });
    let win_esc = win.clone();
    let linhas_esc = linhas_senha.clone();
    let ctrl = gtk::EventControllerKey::new();
    ctrl.connect_key_pressed(move |_, key, _, state| {
        use gtk::gdk::Key;
        if key == Key::Escape && state.is_empty() {
            limpar_linhas(&linhas_esc);
            win_esc.close();
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    win.add_controller(ctrl);

    (win, cancel, salvar, err, conteudo, linhas_senha)
}

fn ligar_validacao(
    linhas: &LinhasSenha,
    salvar: &gtk::Button,
    err: &gtk::Label,
    validar: ValidarFormulario,
) {
    let atualizar = {
        let linhas = linhas.clone();
        let salvar = salvar.clone();
        let err = err.clone();
        let validar = validar.clone();
        move || salvar.set_sensitive(validar(&linhas, &err))
    };
    for row in linhas.borrow().iter() {
        let atualizar = atualizar.clone();
        row.connect_changed(move |_| atualizar());
    }
    atualizar();
}

/// Uma ou mais senhas; `depois` recebe os textos na ordem dos rótulos.
pub fn pedir_senhas(
    origem: &impl IsA<gtk::Widget>,
    titulo: &str,
    verbo: &str,
    rotulos: &[&str],
    validar_extra: Option<ValidarSenhas>,
    depois: impl FnOnce(Vec<String>) + 'static,
) {
    let (win, _cancel, salvar, err, conteudo, linhas) = janela_base(origem, titulo, verbo);
    for rot in rotulos {
        let row = adw::PasswordEntryRow::new();
        row.set_title(rot);
        conteudo.append(&row);
        linhas.borrow_mut().push(row);
    }

    let validar_extra = validar_extra.unwrap_or_else(|| Rc::new(|_, _| true));
    let validar = Rc::new({
        let validar_extra = validar_extra.clone();
        move |ln: &LinhasSenha, err: &gtk::Label| {
            let vals = textos(ln);
            if vals.iter().any(|v| v.is_empty()) {
                err.set_text(&t!("dash.cofre.error_pass_empty"));
                err.set_visible(true);
                return false;
            }
            if !validar_extra(&vals, err) {
                return false;
            }
            err.set_visible(false);
            true
        }
    });
    ligar_validacao(&linhas, &salvar, &err, validar.clone());

    let depois = Rc::new(RefCell::new(Some(depois)));
    let linhas_salvar = linhas.clone();
    salvar.connect_clicked({
        let win = win.clone();
        let err = err.clone();
        let depois = depois.clone();
        let validar = validar.clone();
        move |_| {
            if !validar(&linhas_salvar, &err) {
                return;
            }
            let vals = textos(&linhas_salvar);
            limpar_linhas(&linhas_salvar);
            if let Some(f) = depois.borrow_mut().take() {
                f(vals);
            }
            win.close();
        }
    });
    win.present();
}

/// Edição de rótulo (sem senha).
pub fn pedir_rotulo(
    origem: &impl IsA<gtk::Widget>,
    titulo: &str,
    verbo: &str,
    valor_inicial: &str,
    placeholder: &str,
    depois: impl FnOnce(String) + 'static,
) {
    let (win, _cancel, salvar, err, conteudo, _linhas) = janela_base(origem, titulo, verbo);
    let row = adw::EntryRow::new();
    row.set_title(placeholder);
    row.set_text(valor_inicial);
    row.set_show_apply_button(false);
    conteudo.append(&row);

    let validar = Rc::new(move |_ln: &LinhasSenha, err: &gtk::Label| {
        err.set_visible(false);
        true
    });
    let linhas_vazias: LinhasSenha = Rc::new(RefCell::new(Vec::new()));
    row.connect_changed({
        let salvar = salvar.clone();
        let err = err.clone();
        let validar = validar.clone();
        let linhas_vazias = linhas_vazias.clone();
        move |_| salvar.set_sensitive(validar(&linhas_vazias, &err))
    });
    salvar.set_sensitive(validar(&linhas_vazias, &err));

    let depois = Rc::new(RefCell::new(Some(depois)));
    salvar.connect_clicked({
        let win = win.clone();
        let err = err.clone();
        let depois = depois.clone();
        let validar = validar.clone();
        let linhas_vazias = linhas_vazias.clone();
        move |_| {
            if !validar(&linhas_vazias, &err) {
                return;
            }
            let v = row.text().to_string();
            if let Some(f) = depois.borrow_mut().take() {
                f(v);
            }
            win.close();
        }
    });
    win.present();
}

/// Guardar texto secreto (senha de uma linha ou várias linhas).
pub fn pedir_texto_secreto(
    origem: &impl IsA<gtk::Widget>,
    titulo: &str,
    rotulo_padrao: &str,
    depois: impl FnOnce(String, String, bool) + 'static,
) {
    let (win, _cancel, salvar, err, conteudo, linhas) =
        janela_base(origem, titulo, &t!("dash.cofre.save"));
    let rotulo = adw::EntryRow::new();
    rotulo.set_title(&t!("dash.cofre.label_placeholder"));
    rotulo.set_text(rotulo_padrao);
    rotulo.set_show_apply_button(false);
    conteudo.append(&rotulo);

    let sw = gtk::Switch::new();
    sw.set_valign(gtk::Align::Center);
    let row_ml = adw::ActionRow::new();
    row_ml.set_title(&t!("dash.cofre.multiline_switch"));
    row_ml.add_suffix(&sw);
    row_ml.set_activatable_widget(Some(&sw));
    conteudo.append(&row_ml);

    let aviso_ml = gtk::Label::new(Some(&t!("dash.cofre.multiline_warn")));
    aviso_ml.set_wrap(true);
    aviso_ml.set_xalign(0.0);
    aviso_ml.add_css_class("warning");
    aviso_ml.set_visible(false);
    conteudo.append(&aviso_ml);

    let senha = adw::PasswordEntryRow::new();
    senha.set_title(&t!("dash.cofre.secret_text"));
    conteudo.append(&senha);
    linhas.borrow_mut().push(senha.clone());

    let texto_ml = gtk::TextView::new();
    texto_ml.set_height_request(100);
    texto_ml.set_monospace(true);
    texto_ml.set_visible(false);
    let scroll_ml = gtk::ScrolledWindow::builder()
        .child(&texto_ml)
        .min_content_height(100)
        .build();
    scroll_ml.set_visible(false);
    conteudo.append(&scroll_ml);

    let sw_val = sw.clone();
    let validar = Rc::new({
        let senha = senha.clone();
        let texto_ml = texto_ml.clone();
        move |_ln: &LinhasSenha, err: &gtk::Label| {
            let vazio = if sw_val.is_active() {
                let buffer = texto_ml.buffer();
                let (a, b) = buffer.bounds();
                buffer.text(&a, &b, true).is_empty()
            } else {
                senha.text().is_empty()
            };
            if vazio {
                err.set_text(&t!("dash.cofre.error_empty_text"));
                err.set_visible(true);
                return false;
            }
            err.set_visible(false);
            true
        }
    });

    let revalidar = {
        let salvar = salvar.clone();
        let err = err.clone();
        let validar = validar.clone();
        let linhas_v = linhas.clone();
        move || salvar.set_sensitive(validar(&linhas_v, &err))
    };
    sw.connect_active_notify({
        let senha = senha.clone();
        let scroll_ml = scroll_ml.clone();
        let aviso_ml = aviso_ml.clone();
        let texto_ml = texto_ml.clone();
        let revalidar = revalidar.clone();
        move |s| {
            let on = s.is_active();
            aviso_ml.set_visible(on);
            scroll_ml.set_visible(on);
            senha.set_visible(!on);
            if !on {
                texto_ml.buffer().set_text("");
            } else {
                senha.set_text("");
            }
            revalidar();
        }
    });
    senha.connect_changed({
        let revalidar = revalidar.clone();
        move |_| revalidar()
    });
    texto_ml.buffer().connect_changed({
        let revalidar = revalidar.clone();
        move |_| revalidar()
    });
    revalidar();

    let depois = Rc::new(RefCell::new(Some(depois)));
    salvar.connect_clicked({
        let win = win.clone();
        let err = err.clone();
        let depois = depois.clone();
        let validar = validar.clone();
        let senha = senha.clone();
        let texto_ml = texto_ml.clone();
        let rotulo = rotulo.clone();
        let linhas = linhas.clone();
        move |_| {
            if !validar(&linhas, &err) {
                return;
            }
            let multiline = sw.is_active();
            let texto = if multiline {
                let buffer = texto_ml.buffer();
                let (a, b) = buffer.bounds();
                buffer.text(&a, &b, true).to_string()
            } else {
                senha.text().to_string()
            };
            let rot = rotulo.text().to_string();
            senha.set_text("");
            texto_ml.buffer().set_text("");
            sw.set_active(false);
            if let Some(f) = depois.borrow_mut().take() {
                f(rot, texto, multiline);
            }
            win.close();
        }
    });
    win.present();
}

#[cfg(test)]
pub(crate) fn janela_qa_senhas(titulo: &str, verbo: &str, rotulos: &[&str]) -> adw::Window {
    let ancora = gtk::Window::new();
    let (win, _cancel, salvar, err, conteudo, linhas) = janela_base(&ancora, titulo, verbo);
    for rot in rotulos {
        let row = adw::PasswordEntryRow::new();
        row.set_title(rot);
        conteudo.append(&row);
        linhas.borrow_mut().push(row);
    }
    salvar.set_sensitive(true);
    err.set_visible(false);
    win
}

#[cfg(test)]
pub(crate) fn janela_qa_guardar_texto() -> adw::Window {
    let ancora = gtk::Window::new();
    let (win, _cancel, salvar, err, conteudo, linhas) = janela_base(
        &ancora,
        &t!("dash.cofre.guardar_titulo"),
        &t!("dash.cofre.save"),
    );
    let rotulo = adw::EntryRow::new();
    rotulo.set_title(&t!("dash.cofre.label_placeholder"));
    conteudo.append(&rotulo);
    let sw = gtk::Switch::new();
    let row_ml = adw::ActionRow::new();
    row_ml.set_title(&t!("dash.cofre.multiline_switch"));
    row_ml.add_suffix(&sw);
    conteudo.append(&row_ml);
    let senha = adw::PasswordEntryRow::new();
    senha.set_title(&t!("dash.cofre.secret_text"));
    conteudo.append(&senha);
    linhas.borrow_mut().push(senha);
    salvar.set_sensitive(true);
    err.set_visible(false);
    win
}
