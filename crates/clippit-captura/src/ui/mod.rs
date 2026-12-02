//! A interface: uma janela por monitor com a tela congelada, a seleção e as barras.

mod barras;
mod cena;
mod edicao;
mod ferramentas;
mod ia;
mod icone;
mod painel_ia;
#[cfg(test)]
mod qa_ia;
#[cfg(test)]
mod qa_visual;
mod sessao;

pub use sessao::{Entrada, Modo, Sessao};
