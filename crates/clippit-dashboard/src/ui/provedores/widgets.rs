//! Peças da página no padrão do painel: os botões `clip-*`, os selos `clip-pill` e as linhas.
//!
//! Tudo o que fica à direita de uma linha nasce aqui já com `valign(Center)`: sem isso o botão estica até a
//! altura da linha (era o que acontecia com "Remover", "Entrar" e "Abrir"). Os botões seguem os do resto do
//! painel: neutro (`clip-btn`) para a ação de sempre e vermelho (`clip-danger`) só para o que apaga algo.

use super::apresentacao::Tom;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;

/// Botão neutro: a ação comum de uma linha.
pub(super) fn botao(rotulo: &str) -> gtk::Button {
    let botao = gtk::Button::with_label(rotulo);
    botao.add_css_class("clip-btn");
    botao.set_valign(gtk::Align::Center);
    botao
}

/// Botão azul: a ação principal de uma janela (só uma por janela, como o "Salvar" ou o "Usar").
pub(super) fn botao_primario(rotulo: &str) -> gtk::Button {
    let botao = gtk::Button::with_label(rotulo);
    botao.add_css_class("clip-primary");
    botao.set_valign(gtk::Align::Center);
    botao
}

/// Botão vermelho, para o que apaga algo. Quem usa pede confirmação antes.
pub(super) fn botao_perigo(rotulo: &str) -> gtk::Button {
    let botao = gtk::Button::with_label(rotulo);
    botao.add_css_class("clip-danger");
    botao.set_valign(gtk::Align::Center);
    botao
}

/// Selo de estado (verde, cinza ou âmbar), como o "Ligado/Desligado" da página Corretor.
pub(super) fn selo(texto: &str, tom: Tom) -> gtk::Label {
    let selo = gtk::Label::new(None);
    selo.add_css_class("clip-pill");
    selo.set_valign(gtk::Align::Center);
    pintar_selo(&selo, texto, tom);
    selo
}

pub(super) fn pintar_selo(selo: &gtk::Label, texto: &str, tom: Tom) {
    selo.set_text(texto);
    for classe in ["on", "off", "warn"] {
        selo.remove_css_class(classe);
    }
    selo.add_css_class(match tom {
        Tom::Ok => "on",
        Tom::Neutro => "off",
        Tom::Aviso => "warn",
    });
}

/// Linha de título e subtítulo. Sem marcação Pango: nomes de provedores e mensagens de erro vêm de fora e
/// um `<` ou `&` no meio deles apagaria o texto.
pub(super) fn linha(titulo: &str, subtitulo: &str) -> adw::ActionRow {
    let linha = adw::ActionRow::new();
    linha.set_use_markup(false);
    linha.set_title(titulo);
    linha.set_subtitle(subtitulo);
    linha
}

/// Texto de aviso (âmbar) no corpo de uma linha que abre: ocupa a largura toda e quebra a linha.
pub(super) fn linha_aviso(texto: &str) -> gtk::ListBoxRow {
    let rotulo = gtk::Label::new(Some(texto));
    rotulo.add_css_class("clip-warn");
    rotulo.set_wrap(true);
    rotulo.set_xalign(0.0);
    rotulo.set_hexpand(true);
    rotulo.set_margin_start(14);
    rotulo.set_margin_end(14);
    rotulo.set_margin_top(8);
    rotulo.set_margin_bottom(10);
    let linha = gtk::ListBoxRow::new();
    linha.set_activatable(false);
    linha.set_selectable(false);
    linha.set_child(Some(&rotulo));
    linha
}

/// Abre uma página no navegador. Só http(s): o endereço vem do catálogo ou do programa de login.
pub(super) fn abrir_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    if let Err(e) =
        gtk::gio::AppInfo::launch_default_for_uri(url, None::<&gtk::gio::AppLaunchContext>)
    {
        eprintln!("❌ Não consegui abrir {url}: {e}");
    }
}

/// Um botão que abre uma página no navegador.
pub(super) fn botao_de_pagina(rotulo: &str, url: &str) -> gtk::Button {
    let b = botao(rotulo);
    let url = url.to_string();
    b.connect_clicked(move |_| abrir_url(&url));
    b
}
