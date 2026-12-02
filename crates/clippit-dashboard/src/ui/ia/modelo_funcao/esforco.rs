//! O esforço do modelo de nuvem de uma função, dentro do menu do modelo: pílulas (Auto, Baixo, Médio…) e a frase
//! do nível escolhido.

use crate::ui::conf;
use crate::ui::esforco;
use crate::ui::kit::ajustes;
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::Cell;
use std::rc::Rc;

/// O bloco do esforço. Escolher uma pílula grava o `esforco_<função>` na hora e chama `ao_mudar`, para o botão do
/// modelo (que leva o nível no nome) ser refeito. `guardado` é o nível gravado agora (`None` = Auto).
pub fn secao(
    niveis: &[String],
    guardado: Option<&str>,
    chave: String,
    ao_mudar: Rc<dyn Fn()>,
) -> gtk::Box {
    let corpo = gtk::Box::new(gtk::Orientation::Vertical, 8);
    corpo.set_margin_start(10);
    corpo.set_margin_end(10);
    corpo.set_margin_top(4);
    corpo.set_margin_bottom(4);
    let titulo = gtk::Label::new(Some(&t!("dash.modelos.esforco_chip")));
    titulo.add_css_class("clip-nome");
    titulo.set_xalign(0.0);
    corpo.append(&titulo);
    let pilulas = gtk::FlowBox::new();
    pilulas.set_selection_mode(gtk::SelectionMode::None);
    pilulas.set_homogeneous(false);
    pilulas.set_max_children_per_line(8);
    pilulas.set_column_spacing(6);
    pilulas.set_row_spacing(6);
    corpo.append(&pilulas);
    let frase = gtk::Label::new(None);
    frase.add_css_class("clip-muted");
    frase.set_wrap(true);
    frase.set_xalign(0.0);
    frase.set_yalign(0.0);
    frase.set_height_request(36);
    corpo.append(&frase);

    // Auto primeiro, depois cada nível que o modelo aceita.
    let mut linhas: Vec<Option<String>> = vec![None];
    linhas.extend(niveis.iter().cloned().map(Some));
    let linhas = Rc::new(linhas);
    let posicao = guardado
        .and_then(|g| linhas.iter().position(|n| n.as_deref() == Some(g)))
        .unwrap_or(0);
    let montando = Rc::new(Cell::new(true));
    let mut primeiro: Option<gtk::ToggleButton> = None;
    for (i, nivel) in linhas.iter().enumerate() {
        let texto = nivel.as_deref().map_or_else(
            || t!("dash.modelos.esforco_auto").into(),
            esforco::rotulo_pilula,
        );
        let b = gtk::ToggleButton::with_label(&texto);
        b.add_css_class("clip-nivel");
        b.set_focus_on_click(false);
        if let Some(p) = &primeiro {
            b.set_group(Some(p));
        } else {
            primeiro = Some(b.clone());
        }
        b.set_active(i == posicao);
        b.connect_toggled({
            let (linhas, frase, montando, chave, ao_mudar) = (
                linhas.clone(),
                frase.clone(),
                montando.clone(),
                chave.clone(),
                ao_mudar.clone(),
            );
            move |b| {
                if !b.is_active() {
                    return;
                }
                let nivel = linhas[i].clone();
                frase.set_text(&frase_do_nivel(nivel.as_deref()));
                if montando.get() {
                    return;
                }
                let novo = nivel.unwrap_or_default();
                if conf::get(&chave).unwrap_or_default().trim() != novo {
                    ajustes::salvar_conf(&chave, &novo);
                }
                ao_mudar();
            }
        });
        pilulas.insert(&b, -1);
    }
    montando.set(false);
    // A pílula que já nasce ligada não dispara o sinal: a frase dela entra aqui.
    frase.set_text(&frase_do_nivel(linhas[posicao].as_deref()));
    corpo
}

fn frase_do_nivel(nivel: Option<&str>) -> String {
    match nivel {
        Some(n) => esforco::descricao(n),
        None => t!("dash.modelos.esforco_decide_tarefa").into(),
    }
}
