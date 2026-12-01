//! Subpágina da Escrita: pausas, modelo local e modo jogo.

use crate::ui::corretor::page::{grupo_modelo_local, grupo_tempos};
use crate::ui::kit::Pagina;
use gtk::prelude::WidgetExt;

pub fn create_page() -> gtk::Widget {
    let (modelo, refresh) = grupo_modelo_local();
    let pagina = Pagina::nova().com(&grupo_tempos()).com(&modelo).construir();
    pagina.connect_map(move |_| refresh());
    pagina
}
