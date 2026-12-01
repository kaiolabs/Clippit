//! Ditado global (falar e o texto aparecer no campo em foco). Antes ficava na tela de Atalhos, misturado com
//! as teclas; aqui ficam os ajustes do recurso, e a tecla para ditar continua em Atalhos.

use crate::ui::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{grupo, linha_escolha, linha_liga_conf, linha_link};
use crate::ui::kit::nav::Destino;
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

pub fn grupo_ditado() -> adw::PreferencesGroup {
    let g = grupo(&t!("dash.ditado.titulo"), Some(&t!("dash.ditado.desc")));
    g.add(&linha_liga_conf(
        &t!("dash.ditado.ligar_titulo"),
        &t!("dash.ditado.ligar_desc"),
        "ditado_global",
        false,
    ));
    let modo_atual = conf::get("ditado_modo").unwrap_or_else(|| "texto".into());
    g.add(&linha_escolha(
        &t!("dash.ditado.modo_titulo"),
        &t!("dash.ditado.modo_desc"),
        &[
            ("texto", &*t!("dash.ditado.modo_texto")),
            ("ia", &*t!("dash.ditado.modo_ia")),
        ],
        &modo_atual,
        |id| ajustes::salvar_conf("ditado_modo", id),
    ));
    g.add(&linha_liga_conf(
        &t!("dash.ditado.limpar_titulo"),
        &t!("dash.ditado.limpar_desc"),
        "ditado_limpar",
        false,
    ));
    g.add(&linha_link(
        &t!("dash.ditado.nuvem_titulo"),
        &t!("dash.ditado.nuvem_desc"),
        Destino::IaNuvem,
    ));
    g
}
