//! Selos de estado ("Ligado", "Experimental", "Falta entrar") e teclas de atalho, sempre com o mesmo visual.

use gtk::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tom {
    /// Informação neutra ("Desligado", "Experimental").
    Neutro,
    /// Está funcionando.
    Ligado,
    /// Pede atenção ("Falta entrar", "Não instalado").
    Aviso,
    /// Destaque (a opção recomendada).
    Destaque,
}

impl Tom {
    fn classe(self) -> &'static str {
        match self {
            Tom::Neutro => "off",
            Tom::Ligado => "on",
            Tom::Aviso => "warn",
            Tom::Destaque => "accent",
        }
    }
}

pub fn selo(texto: &str, tom: Tom) -> gtk::Label {
    let selo = gtk::Label::new(Some(texto));
    selo.add_css_class("clip-pill");
    selo.add_css_class(tom.classe());
    selo.set_valign(gtk::Align::Center);
    selo
}

/// Uma tecla de atalho ("Alt+K") desenhada como tecla.
pub fn tecla(texto: &str) -> gtk::Label {
    let tecla = gtk::Label::new(Some(texto));
    tecla.add_css_class("clip-key");
    tecla.set_valign(gtk::Align::Center);
    tecla
}
