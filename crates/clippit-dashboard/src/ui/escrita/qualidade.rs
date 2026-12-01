//! Subpágina da Escrita: a prova de qualidade do corretor.

use crate::ui::kit::Pagina;

pub fn create_page() -> gtk::Widget {
    Pagina::nova().construir()
}
