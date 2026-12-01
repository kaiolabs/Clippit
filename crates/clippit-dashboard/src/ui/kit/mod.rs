//! Biblioteca única de componentes do painel.
//!
//! Toda página monta a tela só com isto: a mesma largura centralizada, as mesmas linhas, os mesmos estados
//! vazios, avisos e confirmações. Nenhuma página monta `gtk::Switch`, margens ou caixas de confirmação à mão,
//! e nenhuma grava configuração por conta própria: quem grava é o `ajustes`, que avisa o usuário se falhar.

// Transitório: enquanto as páginas migram para o kit, nem todo componente tem usuário ainda.
#![allow(dead_code)]

pub mod ajustes;
pub mod arquivos;
pub mod dialogos;
pub mod estados;
pub mod linhas;
pub mod nav;
pub mod pagina;
pub mod selos;
pub mod toast;

pub use nav::Destino;
pub use pagina::Pagina;
