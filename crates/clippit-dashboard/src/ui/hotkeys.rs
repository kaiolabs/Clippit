//! Atalhos globais do Clippit e subpágina dos atalhos de dentro do lançador.

use crate::ui::atalhos::{self, editable_row, titulo_grupo};
use crate::ui::kit::linhas::{botao, grupo, linha_info, linha_link_resumo, nota, Estilo};
use crate::ui::kit::selos::tecla;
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
    let linha = linha_info(
        &t!("dash.atalhos.historico_titulo"),
        &t!("dash.atalhos.historico_desc"),
    );
    let rotulo = tecla(&historico_formato(
        &config.hotkeys.show_history_modifier,
        &config.hotkeys.show_history_key,
    ));
    let trocar = botao(&t!("dash.atalhos.trocar"), Estilo::Normal);
    let rotulo_c = rotulo.clone();
    trocar.connect_clicked(move |b| {
        let rotulo = rotulo_c.clone();
        atalhos::capturar_historico(b.root().and_downcast_ref::<gtk::Window>(), move |texto| {
            rotulo.set_text(&texto);
        });
    });
    let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    caixa.append(&rotulo);
    caixa.append(&trocar);
    linha.add_suffix(&caixa);
    linha
}

/// Um grupo de atalhos; `primeira` é uma linha que abre o grupo (o atalho do histórico, que não vem da tabela).
fn grupo_ids(
    id_grupo: &'static str,
    ids: &'static [&'static str],
    primeira: Option<adw::ActionRow>,
) -> adw::PreferencesGroup {
    let g = grupo(&titulo_grupo(id_grupo), None);
    if let Some(linha) = primeira {
        g.add(&linha);
    }
    for id in ids {
        if atalhos::atalho_de(id).is_some() {
            g.add(&editable_row(id));
        }
    }
    g
}

pub fn create_page() -> gtk::Widget {
    let config = Config::load().unwrap_or_default();
    let mut pagina = Pagina::nova().com(&nota(&t!("dash.atalhos.pagina_desc")));
    for (i, (id_grupo, ids)) in atalhos::MAIN_GROUPS.iter().enumerate() {
        // O atalho do histórico abre o primeiro grupo ("Abrir"): é mais um jeito de abrir uma janela do Clippit.
        let historico = (i == 0).then(|| linha_historico(&config));
        pagina = pagina.com(&grupo_ids(id_grupo, ids, historico));
    }
    let resumo = || {
        let n = atalhos::INNER.len();
        if n == 1 {
            t!("dash.atalhos.n_atalhos_um").to_string()
        } else {
            t!("dash.atalhos.n_atalhos_varios", n = n).to_string()
        }
    };
    let dentro = grupo("", None);
    dentro.add(&linha_link_resumo(
        &t!("dash.atalhos.lancador_link_titulo"),
        &t!("dash.atalhos.lancador_link_desc"),
        Destino::AtalhosLancador,
        resumo,
    ));
    dentro.add(&linha_link_resumo(
        &t!("dash.atalhos.fixas_link_titulo"),
        &t!("dash.atalhos.fixas_link_desc"),
        Destino::AtalhosFixas,
        || t!("dash.atalhos.fixas_resumo").to_string(),
    ));
    pagina.com(&dentro).construir()
}

pub fn create_page_lancador() -> gtk::Widget {
    let mut pagina = Pagina::nova().com(&nota(&t!("dash.atalhos.pagina_desc")));
    for (id_grupo, ids) in atalhos::INNER_GROUPS {
        pagina = pagina.com(&grupo_ids(id_grupo, ids, None));
    }
    pagina.construir()
}
