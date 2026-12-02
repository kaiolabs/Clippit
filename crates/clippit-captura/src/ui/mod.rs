//! A interface: uma janela por monitor com a tela congelada, a seleção e as barras.

mod barras;
mod cena;
mod edicao;
mod ferramentas;
mod icone;
#[cfg(test)]
mod qa_visual;
mod sessao;

pub use sessao::{Entrada, Modo, Sessao};
