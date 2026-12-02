//! A chave geral da IA e uma linha por função, com o interruptor e o modelo que ela usa. Antes ficavam em
//! "Geral", misturadas com histórico e imagens.

use super::modelo_funcao::{Contexto, FUNCOES};
use crate::ui::backend;
use crate::ui::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{grupo, linha_liga};
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::rc::Rc;

/// Devolve o grupo da chave geral e o das funções. Desligar a IA apaga o que está carregado na memória e deixa
/// as funções cinzas (o valor de cada uma fica guardado para quando a IA voltar).
pub fn grupos() -> (adw::PreferencesGroup, adw::PreferencesGroup) {
    grupos_com(Contexto::novo())
}

/// Como `grupos`, com o contexto dos modelos já em mãos (a tela de QA o entrega com dados de mentira).
pub(crate) fn grupos_com(ctx: Rc<Contexto>) -> (adw::PreferencesGroup, adw::PreferencesGroup) {
    let funcoes = grupo(
        &t!("dash.ia.funcoes_titulo"),
        Some(&t!("dash.ia.funcoes_desc")),
    );
    for funcao in FUNCOES {
        let linha = ctx.linha(funcao);
        funcoes.add(&linha.linha);
        funcoes.add(&linha.aviso);
    }
    ctx.atualizar_todas();
    // Quem muda o modelo em outra tela (o seletor da nuvem, a tela Modelos locais) vê o valor novo ao voltar.
    funcoes.connect_map({
        let ctx = ctx.clone();
        move |_| ctx.ao_mostrar()
    });

    let estado = grupo(
        &t!("dash.ia.estado_titulo"),
        Some(&t!("dash.ia.estado_desc")),
    );
    estado.add(&linha_liga(
        &t!("dash.ia.usar_titulo"),
        &t!("dash.ia.usar_desc"),
        conf::get_bool("ia", true),
        move |ligada| {
            ajustes::salvar_conf("ia", ajustes::texto_bool(ligada));
            ctx.atualizar_todas();
            if !ligada {
                backend::restart_ai();
            }
        },
    ));
    (estado, funcoes)
}
