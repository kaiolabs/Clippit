//! Escrita: o corretor de texto e o ditado por voz.

pub mod apps;
pub mod desempenho;
mod ditado;
pub mod qualidade;
pub mod selo;

use super::corretor::page::{grupo_corretor, grupo_mais_ajustes, grupo_o_que_corrigir};
use crate::ui::kit::Pagina;

pub fn create_page() -> gtk::Widget {
    Pagina::nova()
        .com(&grupo_corretor())
        .com(&grupo_o_que_corrigir())
        .com(&ditado::grupo_ditado())
        .com(&grupo_mais_ajustes())
        .construir()
}
