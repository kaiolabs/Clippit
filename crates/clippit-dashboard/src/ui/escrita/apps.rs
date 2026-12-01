//! Subpágina da Escrita: apps em que o corretor não aparece.

use crate::ui::kit::Pagina;

pub fn create_page() -> gtk::Widget {
    Pagina::nova().construir()
}
