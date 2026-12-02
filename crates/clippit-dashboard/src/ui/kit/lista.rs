//! Lista que a pessoa edita: um campo para acrescentar, os itens com o botão de tirar e, quando vazia, uma
//! explicação. É o que "Apps ignorados" (Privacidade e Escrita) e qualquer lista parecida usam, para ficar tudo
//! num grupo só, com o mesmo espaçamento e o mesmo jeito de tirar um item.

use adw::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// Um item da lista. `valor` é o que `remover` recebe de volta; os outros campos só mudam o que aparece.
pub struct Item {
    pub valor: String,
    pub titulo: String,
    pub subtitulo: String,
    /// Imagem à esquerda (o ícone do app, por exemplo).
    pub icone: Option<gtk::Image>,
}

impl Item {
    /// Um item que é só um texto.
    pub fn texto(valor: &str) -> Self {
        Self {
            valor: valor.to_string(),
            titulo: valor.to_string(),
            subtitulo: String::new(),
            icone: None,
        }
    }
}

/// Os textos da lista (todos já traduzidos por quem monta a tela).
pub struct Textos {
    /// Título do campo de digitar ("Adicionar app").
    pub adicionar: String,
    /// Título e explicação mostrados quando a lista está vazia.
    pub vazio_titulo: String,
    pub vazio_descricao: String,
    /// Dica do botão de tirar um item ("Tirar da lista").
    pub remover: String,
}

/// A função que refaz os itens, guardada sem prendê-los na memória.
type Refazer = Rc<RefCell<Option<Weak<dyn Fn()>>>>;

/// Uma linha a mais entre o campo e os itens ("Restaurar a lista padrão"). Recebe a função que refaz os itens,
/// para a ação poder atualizar a lista depois de mudá-la.
pub type Extra = Box<dyn FnOnce(Rc<dyn Fn()>) -> adw::ActionRow>;

/// Preenche `grupo` com o campo de acrescentar, as `extras` e os itens que `ler` devolve. Devolve a função que
/// refaz os itens: chame depois de mudar a lista por outro caminho.
///
/// Os itens ficam sempre depois do campo e das `extras`, no mesmo grupo.
pub fn preencher(
    grupo: &adw::PreferencesGroup,
    textos: Textos,
    extras: Vec<Extra>,
    ler: impl Fn() -> Vec<Item> + 'static,
    adicionar: impl Fn(&str) + 'static,
    remover: impl Fn(&str) + 'static,
) -> Rc<dyn Fn()> {
    let ler: Rc<dyn Fn() -> Vec<Item>> = Rc::new(ler);
    let remover: Rc<dyn Fn(&str)> = Rc::new(remover);
    let titulo_do_campo = textos.adicionar.clone();
    let linhas: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    // O botão de tirar precisa refazer a lista, que por sua vez cria o botão: o elo de volta é fraco para não
    // prender a lista na memória depois que a tela é fechada.
    let refazer: Refazer = Rc::default();

    let recarregar: Rc<dyn Fn()> = Rc::new({
        let (grupo, linhas, refazer) = (grupo.downgrade(), linhas.clone(), refazer.clone());
        move || {
            let Some(grupo) = grupo.upgrade() else { return };
            for linha in linhas.borrow_mut().drain(..) {
                grupo.remove(&linha);
            }
            let itens = ler();
            if itens.is_empty() {
                let linha = adw::ActionRow::new();
                linha.set_title(&textos.vazio_titulo);
                linha.set_subtitle(&textos.vazio_descricao);
                grupo.add(&linha);
                linhas.borrow_mut().push(linha);
                return;
            }
            for item in itens {
                let linha = adw::ActionRow::new();
                linha.set_title(&gtk::glib::markup_escape_text(&item.titulo));
                if !item.subtitulo.is_empty() {
                    linha.set_subtitle(&gtk::glib::markup_escape_text(&item.subtitulo));
                }
                if let Some(icone) = &item.icone {
                    linha.add_prefix(icone);
                }
                let tirar = gtk::Button::from_icon_name("user-trash-symbolic");
                tirar.add_css_class("flat");
                tirar.set_valign(gtk::Align::Center);
                tirar.set_tooltip_text(Some(&textos.remover));
                tirar.update_property(&[gtk::accessible::Property::Label(&textos.remover)]);
                tirar.connect_clicked({
                    let (remover, refazer, valor) =
                        (remover.clone(), refazer.clone(), item.valor.clone());
                    move |_| {
                        remover(&valor);
                        let refazer = refazer.borrow().as_ref().and_then(Weak::upgrade);
                        if let Some(refazer) = refazer {
                            refazer();
                        }
                    }
                });
                linha.add_suffix(&tirar);
                grupo.add(&linha);
                linhas.borrow_mut().push(linha);
            }
        }
    });
    *refazer.borrow_mut() = Some(Rc::downgrade(&recarregar));

    let entrada = adw::EntryRow::new();
    entrada.set_title(&titulo_do_campo);
    entrada.set_show_apply_button(true);
    entrada.connect_apply({
        let recarregar = recarregar.clone();
        move |e| {
            let texto = e.text().trim().to_string();
            if texto.is_empty() {
                return;
            }
            adicionar(&texto);
            e.set_text("");
            recarregar();
        }
    });
    grupo.add(&entrada);
    for extra in extras {
        grupo.add(&extra(recarregar.clone()));
    }
    recarregar();
    recarregar
}
