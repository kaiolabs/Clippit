//! Atalhos globais do Clippit e subpágina dos atalhos de dentro do lançador.

use crate::ui::atalhos::{self, editable_row, titulo_grupo};
use crate::ui::kit::linhas::{grupo, linha_info, linha_link_resumo};
use crate::ui::kit::{Destino, Pagina};
use adw::prelude::*;
use clippit_core::Config;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

fn historico_formato(modificador: &str, tecla: &str) -> String {
    format!(
        "{}+{}",
        atalhos::pretty_modificador(modificador),
        tecla.to_uppercase()
    )
}

fn linha_historico(config: &Config) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&t!("dash.atalhos.historico_titulo"));
    row.set_subtitle(&t!("dash.atalhos.historico_desc"));
    let rotulo = gtk::Label::new(Some(&historico_formato(
        &config.hotkeys.show_history_modifier,
        &config.hotkeys.show_history_key,
    )));
    rotulo.add_css_class("clip-key");
    rotulo.set_valign(gtk::Align::Center);
    let botao = gtk::Button::with_label(&t!("dash.atalhos.trocar"));
    botao.add_css_class("clip-btn");
    botao.set_valign(gtk::Align::Center);
    let rotulo_c = rotulo.clone();
    botao.connect_clicked(move |b| {
        let rotulo = rotulo_c.clone();
        atalhos::capturar_historico(b.root().and_downcast_ref::<gtk::Window>(), move |texto| {
            rotulo.set_text(&texto);
        });
    });
    let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    caixa.append(&rotulo);
    caixa.append(&botao);
    row.add_suffix(&caixa);
    row
}

fn grupo_ids(id_grupo: &'static str, ids: &'static [&'static str]) -> adw::PreferencesGroup {
    let g = grupo(&titulo_grupo(id_grupo), None);
    for id in ids {
        if atalhos::atalho_de(id).is_some() {
            g.add(&editable_row(id));
        }
    }
    g
}

pub fn create_page() -> gtk::Widget {
    let config = Config::load().unwrap_or_default();
    let intro = linha_info(&t!("dash.nav.atalhos"), &t!("dash.atalhos.pagina_desc"));

    let hist = grupo(&t!("dash.atalhos.historico_grupo"), None);
    hist.add(&linha_historico(&config));

    let mut pagina = Pagina::nova().com(&intro).com(&hist);
    for (id_grupo, ids) in atalhos::MAIN_GROUPS {
        pagina = pagina.com(&grupo_ids(id_grupo, ids));
    }
    let resumo = || {
        let n = atalhos::INNER.len();
        if n == 1 {
            t!("dash.atalhos.n_atalhos_um").to_string()
        } else {
            t!("dash.atalhos.n_atalhos_varios", n = n).to_string()
        }
    };
    let link = linha_link_resumo(
        &t!("dash.atalhos.lancador_link_titulo"),
        &t!("dash.atalhos.lancador_link_desc"),
        Destino::AtalhosLancador,
        resumo,
    );
    pagina.com(&link).construir()
}

pub fn create_page_lancador() -> gtk::Widget {
    let mut pagina = Pagina::nova().com(&linha_info(
        &t!("dash.atalhos.lancador_link_titulo"),
        &t!("dash.atalhos.pagina_desc"),
    ));
    for (id_grupo, ids) in atalhos::INNER_GROUPS {
        pagina = pagina.com(&grupo_ids(id_grupo, ids));
    }
    pagina.construir()
}
