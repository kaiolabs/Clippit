//! Estados que toda página pode ter além do normal: vazio, e aviso (serviço fora do ar, algo a configurar).

use adw::prelude::*;
use libadwaita as adw;

/// "Nada aqui ainda": ícone, título e, se ajudar, o que fazer. Entra direto na página.
pub fn estado_vazio(icone: &str, titulo: &str, descricao: Option<&str>) -> adw::StatusPage {
    let pagina = adw::StatusPage::new();
    pagina.set_icon_name(Some(icone));
    pagina.set_title(titulo);
    pagina.set_description(descricao);
    pagina.add_css_class("compact");
    pagina
}

/// Faixa de aviso no alto da página ("o daemon não responde", "falta instalar o motor").
pub fn aviso(texto: &str) -> adw::Banner {
    let faixa = adw::Banner::new(texto);
    faixa.set_revealed(true);
    faixa
}

/// Faixa de aviso com um botão que resolve ("Tentar de novo", "Instalar").
pub fn aviso_com_acao(texto: &str, rotulo: &str, ao_clicar: impl Fn() + 'static) -> adw::Banner {
    let faixa = aviso(texto);
    faixa.set_button_label(Some(rotulo));
    faixa.connect_button_clicked(move |_| ao_clicar());
    faixa
}
