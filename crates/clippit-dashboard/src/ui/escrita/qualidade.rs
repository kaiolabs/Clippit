//! Subpágina da Escrita: prova de qualidade do corretor.

use crate::ui::corretor::page::grupo_qualidade;
use crate::ui::kit::Pagina;

pub fn create_page() -> gtk::Widget {
    let ancora = gtk::Box::new(gtk::Orientation::Vertical, 0);
    Pagina::nova().com(&grupo_qualidade(&ancora)).construir()
}
