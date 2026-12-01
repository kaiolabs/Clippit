//! Subpágina da Escrita: pausa, tamanho do trecho e modelo local do corretor.

use crate::ui::kit::Pagina;

pub fn create_page() -> gtk::Widget {
    Pagina::nova().construir()
}
