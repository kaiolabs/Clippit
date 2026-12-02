//! Seletor de modelos: a janela onde a pessoa escolhe o provedor e o modelo e diz em qual tarefa usar.
//!
//! - `modelo`, `provedor`, `tarefas`: o que se sabe de cada coisa, em funções puras (com testes);
//! - `lista`, `detalhes`, `esforco`, `montagem`: os widgets;
//! - `janela`: junta tudo e fala com o `clippit-correct`.
//!
//! O nome dos níveis de esforço e o que cada um quer dizer ficam em `crate::ui::esforco`.

pub mod agente;
mod agente_ui;
mod aplicar;
mod detalhes;
mod esforco;
mod janela;
mod lista;
mod modelo;
mod montagem;
mod provedor;
mod tarefas;
mod usar_em;

#[cfg(test)]
pub(crate) mod qa_visual;

use gtk::prelude::*;
use janela::{abrir, Entrada};
use serde_json::Value;
use std::rc::Rc;

/// Abre o seletor já no provedor que o JSON de `--provedores` descreve, a partir de um botão da página
/// Provedores. Dá para trocar de provedor dentro da janela.
pub(super) fn escolher_do_provedor(origem: &impl IsA<gtk::Widget>, p: &Value) {
    abrir(Entrada {
        parent: origem.root().and_downcast::<gtk::Window>(),
        provedor: p["id"].as_str().map(str::to_string),
        tarefa: None,
        ao_terminar: Rc::new(|_| {}),
    });
}

/// Abre o seletor a partir de uma tarefa da página Modelos de IA: ele já vem com essa tarefa escolhida e
/// no provedor do modelo que ela usa hoje. `on_done(true)` quando um modelo foi gravado.
pub fn escolher_modelo_nuvem(
    parent: Option<gtk::Window>,
    tarefa_id: Option<&str>,
    on_done: Rc<dyn Fn(bool)>,
) {
    abrir(Entrada {
        parent,
        provedor: None,
        tarefa: tarefa_id.map(str::to_string),
        ao_terminar: on_done,
    });
}
