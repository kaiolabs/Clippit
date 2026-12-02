mod agentes_externos;
mod assistente;
mod atalhos;
mod backend;
mod cofre;
mod conf;
mod corretor;
mod corretor_conf;
mod documentos;
mod escrita;
mod esforco;
mod funcionalidades;
mod general;
mod hotkeys;
mod ia;
mod ia_ref;
mod kit;
mod lancador;
mod modelos;
mod privacy;
mod provedores;
#[cfg(test)]
mod qa_visual;
mod regras;
mod regras_form;
mod shell;
pub mod style;
mod teclas_fixas;
#[cfg(test)]
pub(crate) mod testes_i18n;
#[cfg(test)]
mod testes_padrao;

use gtk::prelude::*;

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

/// O conteúdo da janela do painel (barra lateral, páginas e avisos).
pub fn create_content() -> gtk::Widget {
    shell::criar_conteudo()
}
