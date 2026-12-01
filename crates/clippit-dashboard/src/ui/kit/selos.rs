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
}

impl Tom {
    fn classe(self) -> &'static str {
        match self {
            Tom::Neutro => "off",
            Tom::Ligado => "on",
            Tom::Aviso => "warn",
        }
    }
}

pub fn selo(texto: &str, tom: Tom) -> gtk::Label {
    let selo = gtk::Label::new(None);
    selo.add_css_class("clip-pill");
    selo.set_valign(gtk::Align::Center);
    atualizar(&selo, texto, tom);
    selo
}

/// Troca o texto e o tom de um selo que já está na tela (o estado do cofre, por exemplo, muda sem refazer a linha).
pub fn atualizar(selo: &gtk::Label, texto: &str, tom: Tom) {
    selo.set_text(texto);
    for antigo in [Tom::Neutro, Tom::Ligado, Tom::Aviso] {
        selo.remove_css_class(antigo.classe());
    }
    selo.add_css_class(tom.classe());
}

/// Uma tecla de atalho ("Alt+K") desenhada como tecla.
pub fn tecla(texto: &str) -> gtk::Label {
    let tecla = gtk::Label::new(Some(texto));
    tecla.add_css_class("clip-key");
    tecla.set_valign(gtk::Align::Center);
    tecla
}
