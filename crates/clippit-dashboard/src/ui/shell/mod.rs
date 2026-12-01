//! A janela do painel: barra lateral com as seções e, ao lado, a página aberta (com subpáginas por cima).

mod painel;
mod secoes;

use crate::ui::kit::{toast, Destino};
use adw::prelude::*;
use libadwaita as adw;
use painel::Painel;

pub fn criar_conteudo() -> gtk::Widget {
    let sobreposicao = adw::ToastOverlay::new();
    toast::instalar(&sobreposicao);
    Painel::montar(&sobreposicao, Destino::Geral);
    sobreposicao.upcast()
}

/// Posição, na barra lateral, da linha que fica escolhida quando `destino` está aberto: a própria seção ou, numa
/// subpágina, a seção a que ela pertence. Serve ao QA visual para conferir a barra sem depender da imagem.
#[cfg(test)]
pub(super) fn posicao_na_barra(destino: Destino) -> Option<usize> {
    let secao = secoes::subpaginas()
        .iter()
        .find(|s| s.destino == destino)
        .map_or(destino, |s| s.secao);
    secoes::secoes().iter().position(|s| s.destino == secao)
}
