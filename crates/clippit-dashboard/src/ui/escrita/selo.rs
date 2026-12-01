//! Subpágina da Escrita: aparência e comportamento do selo de sugestões.

use crate::ui::corretor::page::{grupo_selo, grupo_teclas_selo};
use crate::ui::kit::Pagina;

pub fn create_page() -> gtk::Widget {
    Pagina::nova()
        .com(&grupo_selo())
        .com(&grupo_teclas_selo())
        .construir()
}
