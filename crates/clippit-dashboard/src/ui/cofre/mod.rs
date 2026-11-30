//! Página Cofre: segredos cifrados, IPC com o daemon e testes com servidor falso.

mod ipc;
mod logic;
mod page;

pub use page::create_page;

#[cfg(test)]
mod testes;
