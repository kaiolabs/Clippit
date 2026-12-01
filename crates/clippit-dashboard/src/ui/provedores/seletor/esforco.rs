//! O cartão "Esforço" embaixo dos detalhes: quanto o modelo selecionado raciocina antes de responder, em pílulas
//! lado a lado (Auto, Baixo, Méd, Alto…), como no Orca.
//!
//! Só aparece para o modelo que tem essa escolha (o programa diz quais níveis ele aceita). Os nomes e
//! o que cada nível quer dizer ficam em `crate::ui::esforco`.

use crate::ui::esforco::{opcoes, opcoes_assinatura, Opcao};
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// O que a janela quer saber quando a pessoa troca o nível.
type Aviso = Option<Rc<dyn Fn()>>;

pub struct Esforco {
    /// O cartão, para a janela posicionar. Nasce escondido.
    pub raiz: gtk::Box,
    pilulas: gtk::FlowBox,
    /// Um botão por linha, na mesma ordem dela (todos no mesmo grupo: só um fica ligado).
    botoes: Rc<RefCell<Vec<gtk::ToggleButton>>>,
    ao_mudar_cb: Rc<RefCell<Aviso>>,
    texto: gtk::Label,
    /// As linhas do menu, na mesma ordem dele. Vazio: o modelo não tem a escolha.
    linhas: Rc<RefCell<Vec<Opcao>>>,
    /// Ligado enquanto o código troca as linhas: os avisos de "mudou" não valem.
    montando: Rc<Cell<bool>>,
}

impl Esforco {
    pub fn novo() -> Esforco {
        let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
        raiz.add_css_class("clip-card");
        raiz.set_size_request(300, -1);
        raiz.set_hexpand(false);
        raiz.set_visible(false);

        let corpo = gtk::Box::new(gtk::Orientation::Vertical, 8);
        corpo.set_margin_start(16);
        corpo.set_margin_end(16);
        corpo.set_margin_top(14);
        corpo.set_margin_bottom(14);
        raiz.append(&corpo);

        let titulo = gtk::Label::new(Some(&t!("dash.modelos.esforco_chip")));
        titulo.add_css_class("clip-nome");
        titulo.set_xalign(0.0);
        corpo.append(&titulo);

        let ajuda = gtk::Label::new(Some(&t!("dash.modelos.esforco_cartao_desc")));
        ajuda.add_css_class("clip-muted");
        ajuda.set_wrap(true);
        ajuda.set_xalign(0.0);
        corpo.append(&ajuda);

        let pilulas = gtk::FlowBox::new();
        pilulas.set_selection_mode(gtk::SelectionMode::None);
        pilulas.set_homogeneous(false);
        pilulas.set_max_children_per_line(8);
        pilulas.set_column_spacing(6);
        pilulas.set_row_spacing(6);
        pilulas.set_margin_top(2);
        corpo.append(&pilulas);

        // Duas linhas sempre reservadas: as frases dos níveis têm tamanhos diferentes e o cartão (e o dos
        // detalhes, em cima dele) não pode mudar de altura a cada nível que a pessoa escolhe.
        let texto = gtk::Label::new(None);
        texto.add_css_class("clip-muted");
        texto.set_wrap(true);
        texto.set_xalign(0.0);
        texto.set_yalign(0.0);
        texto.set_height_request(36);
        corpo.append(&texto);

        Esforco {
            raiz,
            pilulas,
            botoes: Rc::new(RefCell::new(Vec::new())),
            ao_mudar_cb: Rc::new(RefCell::new(None)),
            texto,
            linhas: Rc::new(RefCell::new(Vec::new())),
            montando: Rc::new(Cell::new(false)),
        }
    }

    /// Mostra o menu do modelo selecionado, com `escolhido` (um dos `esforcos`) marcado; `None` marca o
    /// padrão do programa. Sem níveis, o cartão some.
    pub fn definir(
        &self,
        esforcos: &[String],
        padrao: Option<&str>,
        escolhido: Option<&str>,
        tarefa: Option<&str>,
        esforco_padrao: Option<&HashMap<String, String>>,
    ) {
        let linhas = match (tarefa, esforco_padrao) {
            (Some(t), Some(map)) if !map.is_empty() => opcoes_assinatura(esforcos, padrao, t, map),
            _ => opcoes(esforcos, padrao),
        };
        if linhas.is_empty() {
            self.linhas.borrow_mut().clear();
            self.raiz.set_visible(false);
            return;
        }
        // Sem nível (ou um que o modelo não tem): a primeira linha, o padrão do programa.
        let posicao = escolhido
            .and_then(|n| linhas.iter().position(|o| o.nivel.as_deref() == Some(n)))
            .unwrap_or(0);
        self.montando.set(true);
        *self.linhas.borrow_mut() = linhas.clone();
        self.montar_pilulas(&linhas, posicao);
        self.montando.set(false);
        mostrar_descricao(&self.texto, &linhas, posicao);
        self.raiz.set_visible(true);
    }

    /// Refaz as pílulas (uma por linha) com a `posicao` ligada.
    fn montar_pilulas(&self, linhas: &[Opcao], posicao: usize) {
        while let Some(filho) = self.pilulas.first_child() {
            self.pilulas.remove(&filho);
        }
        let mut botoes: Vec<gtk::ToggleButton> = Vec::new();
        for (i, linha) in linhas.iter().enumerate() {
            let b = gtk::ToggleButton::with_label(&linha.pilula());
            b.add_css_class("clip-nivel");
            b.set_focus_on_click(false);
            b.set_tooltip_text(Some(&linha.rotulo));
            if let Some(primeiro) = botoes.first() {
                b.set_group(Some(primeiro));
            }
            b.set_active(i == posicao);
            b.connect_toggled({
                let (texto, linhas, montando, cb) = (
                    self.texto.clone(),
                    self.linhas.clone(),
                    self.montando.clone(),
                    self.ao_mudar_cb.clone(),
                );
                move |b| {
                    if !b.is_active() {
                        return;
                    }
                    mostrar_descricao(&texto, &linhas.borrow(), i);
                    if montando.get() {
                        return;
                    }
                    let f = cb.borrow().clone();
                    if let Some(f) = f {
                        f();
                    }
                }
            });
            self.pilulas.insert(&b, -1);
            botoes.push(b);
        }
        *self.botoes.borrow_mut() = botoes;
    }

    /// O nível que a pílula ligada mostra agora; `None` é o padrão do programa (ou um modelo sem a escolha).
    pub fn escolhido(&self) -> Option<String> {
        let linhas = self.linhas.borrow();
        let ligado = self.botoes.borrow().iter().position(|b| b.is_active())?;
        linhas.get(ligado).and_then(|o| o.nivel.clone())
    }

    /// Chama `f` quando a pessoa troca o nível (e só então: trocar as linhas do menu não conta).
    pub fn ao_mudar(&self, f: impl Fn() + 'static) {
        *self.ao_mudar_cb.borrow_mut() = Some(Rc::new(f));
    }
}

/// A frase do nível escolhido, sob as pílulas. Um nível que o painel não conhece fica sem frase (o espaço
/// continua reservado, para o cartão não pular).
fn mostrar_descricao(texto: &gtk::Label, linhas: &[Opcao], posicao: usize) {
    let frase = linhas.get(posicao).map_or("", |o| o.descricao.as_str());
    texto.set_text(frase);
}
