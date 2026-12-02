//! Menu "Usar em" com várias tarefas (popover + checkboxes).

use super::super::widgets::botao;
use super::tarefas::{linha_usar_em, LinhaTarefa};
use crate::ui::conf;
use crate::ui::esforco::chave as chave_esforco;
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

pub struct UsarEm {
    pub caixa: gtk::Box,
    #[allow(dead_code)]
    menu: gtk::MenuButton,
    rotulo_menu: gtk::Label,
    #[allow(dead_code)]
    popover: gtk::Popover,
    lista: gtk::ListBox,
    /// Um checkbox por id de tarefa.
    checks: Rc<RefCell<Vec<(String, gtk::CheckButton)>>>,
    montando: Rc<std::cell::Cell<bool>>,
}

impl UsarEm {
    pub fn novo() -> Self {
        let menu = gtk::MenuButton::new();
        menu.add_css_class("clip-btn");
        menu.set_valign(gtk::Align::Center);

        let rotulo_menu = gtk::Label::new(Some(&t!("dash.seletor.uma_tarefa")));
        rotulo_menu.set_xalign(0.0);
        menu.set_child(Some(&rotulo_menu));

        // O botão fica no canto de baixo, à esquerda: o menu abre para cima e para a direita dele (centrado
        // no botão, o GTK o estreitaria até caber na borda da tela). Quem escolhe o lado é o botão.
        menu.set_direction(gtk::ArrowType::Up);
        let popover = gtk::Popover::new();
        popover.set_has_arrow(true);
        popover.set_halign(gtk::Align::Start);

        let lista = gtk::ListBox::new();
        lista.add_css_class("boxed-list");
        lista.set_selection_mode(gtk::SelectionMode::None);
        lista.set_activate_on_single_click(false);

        // Sem `propagate_natural_height` a janela só pede a altura mínima e o menu abre com uma linha só;
        // sem largura mínima os textos quebram em colunas estreitas.
        let rolagem = gtk::ScrolledWindow::new();
        rolagem.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        rolagem.set_propagate_natural_height(true);
        rolagem.set_size_request(380, -1);
        rolagem.set_max_content_height(360);
        rolagem.set_child(Some(&lista));
        rolagem.set_margin_top(8);
        rolagem.set_margin_bottom(8);
        rolagem.set_margin_start(8);
        rolagem.set_margin_end(8);
        popover.set_child(Some(&rolagem));
        menu.set_popover(Some(&popover));

        let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let titulo = gtk::Label::new(Some(&t!("dash.seletor.usar_em")));
        titulo.add_css_class("clip-muted");
        caixa.append(&titulo);
        caixa.append(&menu);

        UsarEm {
            caixa,
            menu,
            rotulo_menu,
            popover,
            lista,
            checks: Rc::new(RefCell::new(Vec::new())),
            montando: Rc::new(std::cell::Cell::new(false)),
        }
    }

    pub fn montar(&self, linhas: &[LinhaTarefa], marcadas: &[&str]) {
        self.montando.set(true);
        while let Some(filho) = self.lista.first_child() {
            self.lista.remove(&filho);
        }
        self.checks.borrow_mut().clear();
        let set: HashSet<&str> = marcadas.iter().copied().collect();
        for linha in linhas {
            let (id, chave) = linha.tarefa;
            let nome = super::tarefas::nome(linha.tarefa);
            let valor = conf::get(chave).unwrap_or_default();
            let esforco = conf::get(&chave_esforco(id));
            let subtitulo = linha_usar_em(&valor, esforco.as_deref());
            let check = gtk::CheckButton::with_label(&nome);
            check.set_active(set.contains(id));
            check.set_sensitive(linha.habilitada);
            let row = gtk::ListBoxRow::new();
            let coluna = gtk::Box::new(gtk::Orientation::Vertical, 2);
            coluna.set_margin_start(12);
            coluna.set_margin_end(12);
            coluna.set_margin_top(8);
            coluna.set_margin_bottom(8);
            coluna.append(&check);
            let detalhe = gtk::Label::new(Some(&subtitulo));
            detalhe.add_css_class("clip-muted");
            detalhe.set_wrap(true);
            detalhe.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            detalhe.set_max_width_chars(46);
            detalhe.set_xalign(0.0);
            detalhe.set_margin_start(24);
            coluna.append(&detalhe);
            if let Some(motivo) = &linha.motivo {
                let aviso = gtk::Label::new(Some(motivo));
                aviso.add_css_class("clip-warn");
                aviso.set_wrap(true);
                aviso.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                aviso.set_max_width_chars(46);
                aviso.set_xalign(0.0);
                aviso.set_margin_start(24);
                coluna.append(&aviso);
            }
            row.set_child(Some(&coluna));
            row.set_activatable(false);
            self.lista.append(&row);
            self.checks.borrow_mut().push((id.to_string(), check));
        }
        self.montando.set(false);
        self.atualizar_rotulo();
    }

    pub fn marcadas(&self) -> Vec<String> {
        self.checks
            .borrow()
            .iter()
            .filter(|(_, c)| c.is_active())
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn atualizar_rotulo(&self) {
        let n = self.marcadas().len();
        let texto = if n == 0 {
            t!("dash.seletor.nenhuma_tarefa").into_owned()
        } else if n == 1 {
            t!("dash.seletor.uma_tarefa").into_owned()
        } else {
            t!("dash.seletor.n_tarefas", n = n).into_owned()
        };
        self.rotulo_menu.set_text(&texto);
    }

    /// Reconecta avisos depois de `montar` (os widgets são novos).
    pub fn ligar_mudanca_apos_montar(&self, f: Rc<dyn Fn()>) {
        let montando = self.montando.clone();
        let checks = self.checks.borrow().clone();
        for (_, check) in checks {
            let f = f.clone();
            let montando = montando.clone();
            check.connect_toggled(move |_| {
                if montando.get() {
                    return;
                }
                f();
            });
        }
    }
}

/// Rodapé com usar_em, dica visível e botões.
pub struct RodapeMulti {
    pub raiz: gtk::Box,
    pub usar_em: UsarEm,
    pub dica: gtk::Label,
    pub cancelar: gtk::Button,
    pub usar: gtk::Button,
}

pub fn rodape_multi() -> RodapeMulti {
    let usar_em = UsarEm::novo();
    // A dica diz por que o botão está desligado: quebra em até duas linhas em vez de cortar o fim.
    let dica = gtk::Label::new(Some(""));
    dica.add_css_class("clip-muted");
    dica.set_wrap(true);
    dica.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    dica.set_xalign(0.0);
    dica.set_hexpand(true);
    dica.set_width_chars(24);
    dica.set_max_width_chars(64);

    let cancelar = botao(&t!("dash.seletor.cancelar"));
    let usar = super::super::widgets::botao_primario(&t!("dash.seletor.usar_este_modelo"));
    usar.set_sensitive(false);

    let linha = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    linha.add_css_class("clip-rodape");
    linha.append(&usar_em.caixa);
    linha.append(&dica);
    linha.append(&cancelar);
    linha.append(&usar);

    let raiz = gtk::Box::new(gtk::Orientation::Vertical, 4);
    raiz.append(&linha);

    RodapeMulti {
        raiz,
        usar_em,
        dica,
        cancelar,
        usar,
    }
}
