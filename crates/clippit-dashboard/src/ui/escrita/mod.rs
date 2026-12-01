//! Escrita: o corretor de texto e o ditado por voz, os dois jeitos de o Clippit ajudar no que você digita.

pub mod apps;
pub mod desempenho;
mod ditado;
pub mod qualidade;
pub mod selo;

use super::corretor;
use adw::prelude::*;
use libadwaita as adw;

pub fn create_page() -> gtk::Widget {
    let pagina = corretor::create_page();
    if let Some(preferencias) = pagina.downcast_ref::<adw::PreferencesPage>() {
        preferencias.add(&ditado::grupo_ditado());
    }
    pagina
}
