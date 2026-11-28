//! O cartão "Nível de esforço" embaixo dos detalhes: quanto o modelo selecionado raciocina antes de responder.
//!
//! Só aparece para o modelo que tem essa escolha (o programa diz quais níveis ele aceita). Os nomes e
//! o que cada nível quer dizer ficam em `crate::ui::esforco`.

use crate::ui::esforco::{opcoes, opcoes_assinatura, Opcao};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

pub struct Esforco {
    /// O cartão, para a janela posicionar. Nasce escondido.
    pub raiz: gtk::Box,
    menu: gtk::DropDown,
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

        let titulo = gtk::Label::new(Some("Nível de esforço"));
        titulo.add_css_class("clip-nome");
        titulo.set_xalign(0.0);
        corpo.append(&titulo);

        let ajuda = gtk::Label::new(Some("Quanto o modelo raciocina antes de responder."));
        ajuda.add_css_class("clip-muted");
        ajuda.set_wrap(true);
        ajuda.set_xalign(0.0);
        corpo.append(&ajuda);

        let menu = gtk::DropDown::from_strings(&[]);
        menu.set_hexpand(true);
        menu.set_margin_top(2);
        corpo.append(&menu);

        // Duas linhas sempre reservadas: as frases dos níveis têm tamanhos diferentes e o cartão (e o dos
        // detalhes, em cima dele) não pode mudar de altura a cada nível que a pessoa escolhe.
        let texto = gtk::Label::new(None);
        texto.add_css_class("clip-muted");
        texto.set_wrap(true);
        texto.set_xalign(0.0);
        texto.set_yalign(0.0);
        texto.set_height_request(36);
        corpo.append(&texto);

        let esforco = Esforco {
            raiz,
            menu,
            texto,
            linhas: Rc::new(RefCell::new(Vec::new())),
            montando: Rc::new(Cell::new(false)),
        };
        esforco.menu.connect_selected_notify({
            let (linhas, texto) = (esforco.linhas.clone(), esforco.texto.clone());
            move |menu| mostrar_descricao(&texto, &linhas.borrow(), menu.selected() as usize)
        });
        esforco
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
        let rotulos: Vec<&str> = linhas.iter().map(|o| o.rotulo.as_str()).collect();
        // Sem nível (ou um que o modelo não tem): a primeira linha, o padrão do programa.
        let posicao = escolhido
            .and_then(|n| linhas.iter().position(|o| o.nivel.as_deref() == Some(n)))
            .unwrap_or(0);
        self.montando.set(true);
        *self.linhas.borrow_mut() = linhas.clone();
        self.menu.set_model(Some(&gtk::StringList::new(&rotulos)));
        self.menu.set_selected(posicao as u32);
        self.montando.set(false);
        mostrar_descricao(&self.texto, &linhas, posicao);
        self.raiz.set_visible(true);
    }

    /// O nível que o menu mostra agora; `None` é o padrão do programa (ou um modelo sem a escolha).
    pub fn escolhido(&self) -> Option<String> {
        let linhas = self.linhas.borrow();
        linhas
            .get(self.menu.selected() as usize)
            .and_then(|o| o.nivel.clone())
    }

    /// Chama `f` quando a pessoa troca o nível (e só então: trocar as linhas do menu não conta).
    pub fn ao_mudar(&self, f: impl Fn() + 'static) {
        let montando = self.montando.clone();
        self.menu.connect_selected_notify(move |_| {
            if !montando.get() {
                f();
            }
        });
    }
}

/// A frase do nível escolhido, sob o menu. Um nível que o painel não conhece fica sem frase (o espaço
/// continua reservado, para o cartão não pular).
fn mostrar_descricao(texto: &gtk::Label, linhas: &[Opcao], posicao: usize) {
    let frase = linhas.get(posicao).map_or("", |o| o.descricao.as_str());
    texto.set_text(frase);
}
