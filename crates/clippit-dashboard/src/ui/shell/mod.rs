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
