//! Página Cofre: segredos cifrados, IPC com o daemon e testes com servidor falso.

mod ativacao;
mod auxiliar;
mod contexto;
mod formulario;
mod ipc;
mod logic;
mod page;

#[cfg(test)]
pub(crate) mod qa;

#[cfg(test)]
mod regras_qa;

pub use page::create_page;

#[cfg(test)]
mod testes;
