//! A chave geral da IA e uma por função. Antes ficavam em "Geral", misturadas com histórico e imagens.

use crate::ui::backend;
use crate::ui::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{grupo, linha_liga, linha_liga_conf};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

/// Devolve o grupo da chave geral e o das funções. Desligar a IA apaga o que está carregado na memória e deixa
/// as funções cinzas (o valor de cada uma fica guardado para quando a IA voltar).
pub fn grupos() -> (adw::PreferencesGroup, adw::PreferencesGroup) {
    let ia_ligada = conf::get_bool("ia", true);

    let funcoes = grupo(
        &t!("dash.ia.funcoes_titulo"),
        Some(&t!("dash.ia.funcoes_desc")),
    );
    let linhas = [
        linha_liga_conf(
            &t!("dash.ia.chat_titulo"),
            &t!("dash.ia.chat_desc"),
            "ia_chat",
            true,
        ),
        linha_liga_conf(
            &t!("dash.ia.acoes_titulo"),
            &t!("dash.ia.acoes_desc"),
            "ia_acoes",
            true,
        ),
        linha_liga_conf(
            &t!("dash.ia.assistente_titulo"),
            &t!("dash.ia.assistente_desc"),
            "ia_assistente",
            true,
        ),
        linha_liga_conf(
            &t!("dash.ia.corretor_titulo"),
            &t!("dash.ia.corretor_desc"),
            "ia_corretor",
            true,
        ),
        linha_liga_conf(
            &t!("dash.ia.doutor_titulo"),
            &t!("dash.ia.doutor_desc"),
            "ia_doutor",
            true,
        ),
    ];
    for linha in &linhas {
        linha.set_sensitive(ia_ligada);
        funcoes.add(linha);
    }

    let estado = grupo(
        &t!("dash.ia.estado_titulo"),
        Some(&t!("dash.ia.estado_desc")),
    );
    estado.add(&linha_liga(
        &t!("dash.ia.usar_titulo"),
        &t!("dash.ia.usar_desc"),
        ia_ligada,
        move |ligada| {
            ajustes::salvar_conf("ia", ajustes::texto_bool(ligada));
            for linha in &linhas {
                linha.set_sensitive(ligada);
            }
            if !ligada {
                backend::restart_ai();
            }
        },
    ));
    (estado, funcoes)
}
