//! Grupos e linhas: tudo o que uma página de configuração mostra, com o mesmo visual e o mesmo comportamento.
//!
//! Regra de ouro: se a página precisa de um interruptor, um número, uma escolha, um texto, um botão ou um link
//! para outra tela, ela pede aqui. Nada de `gtk::Switch` com margens à mão dentro da página.

use super::ajustes;
use super::nav::{self, Destino};
use crate::ui::conf;
use adw::prelude::*;
use clippit_core::Config;
use libadwaita as adw;
use std::rc::Rc;

/// Como o botão de uma linha de ação aparece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estilo {
    Normal,
    /// A ação principal da tela (azul).
    Principal,
    /// Apaga ou desfaz algo (vermelho).
    Perigo,
}

impl Estilo {
    fn classe(self) -> &'static str {
        match self {
            Estilo::Normal => "clip-btn",
            Estilo::Principal => "clip-primary",
            Estilo::Perigo => "clip-danger",
        }
    }
}

/// Um botão com o estilo do painel.
pub fn botao(rotulo: &str, estilo: Estilo) -> gtk::Button {
    let botao = gtk::Button::with_label(rotulo);
    botao.add_css_class(estilo.classe());
    botao.set_valign(gtk::Align::Center);
    botao
}

/// Grupo de linhas, com título e descrição opcionais.
pub fn grupo(titulo: &str, descricao: Option<&str>) -> adw::PreferencesGroup {
    let grupo = adw::PreferencesGroup::new();
    if !titulo.is_empty() {
        grupo.set_title(titulo);
    }
    if let Some(descricao) = descricao {
        grupo.set_description(Some(descricao));
    }
    grupo
}

/// Grupo com um botão no canto do cabeçalho ("Adicionar…", "Abrir pasta").
pub fn grupo_com_acao(
    titulo: &str,
    descricao: Option<&str>,
    acao: &impl IsA<gtk::Widget>,
) -> adw::PreferencesGroup {
    let grupo = grupo(titulo, descricao);
    grupo.set_header_suffix(Some(acao));
    grupo
}

/// Parágrafo de explicação no pé de um grupo ("Os dados ficam no seu computador…").
pub fn nota(texto: &str) -> gtk::Label {
    let nota = gtk::Label::new(Some(texto));
    nota.set_wrap(true);
    nota.set_xalign(0.0);
    nota.set_margin_top(8);
    nota.add_css_class("clip-nota");
    nota
}

/// Linha só de leitura: título e, se ajudar, uma explicação.
pub fn linha_info(titulo: &str, subtitulo: &str) -> adw::ActionRow {
    let linha = adw::ActionRow::new();
    linha.set_title(titulo);
    linha.set_subtitle(subtitulo);
    linha
}

/// Interruptor. `ao_mudar` roda a cada troca, com o valor novo.
pub fn linha_liga(
    titulo: &str,
    subtitulo: &str,
    ligada: bool,
    ao_mudar: impl Fn(bool) + 'static,
) -> adw::SwitchRow {
    let linha = adw::SwitchRow::new();
    linha.set_title(titulo);
    linha.set_subtitle(subtitulo);
    linha.set_active(ligada);
    linha.connect_active_notify(move |l| ao_mudar(l.is_active()));
    linha
}

/// Interruptor com mais um controle ao lado, entre o texto e o interruptor (o botão que escolhe o modelo de uma
/// função, por exemplo). Quem usa o controle trata o clique dele; clicar no resto da linha liga e desliga.
pub fn linha_liga_com_extra(
    titulo: &str,
    subtitulo: &str,
    ligada: bool,
    extra: &impl IsA<gtk::Widget>,
    ao_mudar: impl Fn(bool) + 'static,
) -> adw::ActionRow {
    let linha = linha_info(titulo, subtitulo);
    let chave = gtk::Switch::new();
    chave.set_valign(gtk::Align::Center);
    chave.set_active(ligada);
    chave.connect_active_notify(move |c| ao_mudar(c.is_active()));
    linha.add_suffix(extra);
    linha.add_suffix(&chave);
    linha.set_activatable_widget(Some(&chave));
    linha
}

/// Interruptor ligado a uma chave do `corretor.conf` (o arquivo que a extensão e a IA também leem).
pub fn linha_liga_conf(
    titulo: &str,
    subtitulo: &str,
    chave: &'static str,
    padrao: bool,
) -> adw::SwitchRow {
    linha_liga(titulo, subtitulo, conf::get_bool(chave, padrao), move |v| {
        ajustes::salvar_conf(chave, ajustes::texto_bool(v));
    })
}

/// Interruptor ligado a um campo do `config.toml`.
pub fn linha_liga_config(
    titulo: &str,
    subtitulo: &str,
    ligada: bool,
    aplicar: impl Fn(&mut Config, bool) + 'static,
) -> adw::SwitchRow {
    linha_liga(titulo, subtitulo, ligada, move |v| {
        ajustes::salvar_config(|c| aplicar(c, v));
    })
}

/// Número com os botões de + e −.
#[allow(clippy::too_many_arguments)]
pub fn linha_numero(
    titulo: &str,
    subtitulo: &str,
    minimo: f64,
    maximo: f64,
    passo: f64,
    valor: f64,
    ao_mudar: impl Fn(f64) + 'static,
) -> adw::SpinRow {
    let linha = adw::SpinRow::with_range(minimo, maximo, passo);
    linha.set_title(titulo);
    linha.set_subtitle(subtitulo);
    linha.set_value(valor);
    linha.connect_value_notify(move |l| ao_mudar(l.value()));
    linha
}

/// Escolha entre opções fixas. `opcoes` são pares (id, rótulo); `ao_mudar` recebe o id da opção escolhida.
pub fn linha_escolha(
    titulo: &str,
    subtitulo: &str,
    opcoes: &[(&str, &str)],
    atual: &str,
    ao_mudar: impl Fn(&str) + 'static,
) -> adw::ComboRow {
    let ids: Vec<String> = opcoes.iter().map(|(id, _)| id.to_string()).collect();
    let rotulos: Vec<&str> = opcoes.iter().map(|(_, rotulo)| *rotulo).collect();
    let linha = adw::ComboRow::new();
    linha.set_title(titulo);
    linha.set_subtitle(subtitulo);
    linha.set_model(Some(&gtk::StringList::new(&rotulos)));
    linha.set_selected(ids.iter().position(|id| id == atual).unwrap_or(0) as u32);
    linha.connect_selected_notify(move |l| {
        if let Some(id) = ids.get(l.selected() as usize) {
            ao_mudar(id);
        }
    });
    linha
}

/// Campo de texto de uma linha. `ao_confirmar` roda com o texto quando o usuário aperta Enter ou o botão ✓.
pub fn linha_texto(
    titulo: &str,
    valor: &str,
    ao_confirmar: impl Fn(&str) + 'static,
) -> adw::EntryRow {
    let linha = adw::EntryRow::new();
    linha.set_title(titulo);
    linha.set_text(valor);
    linha.set_show_apply_button(true);
    linha.connect_apply(move |l| ao_confirmar(l.text().as_str()));
    linha
}

/// Linha com um botão à direita.
pub fn linha_acao(
    titulo: &str,
    subtitulo: &str,
    rotulo: &str,
    estilo: Estilo,
    ao_clicar: impl Fn(&gtk::Button) + 'static,
) -> adw::ActionRow {
    let linha = linha_info(titulo, subtitulo);
    let botao = botao(rotulo, estilo);
    botao.connect_clicked(move |b| ao_clicar(b));
    linha.add_suffix(&botao);
    linha
}

/// Uma opção do menu "⋯" de uma linha ("Renomear", "Apagar").
pub struct AcaoMenu {
    rotulo: String,
    perigosa: bool,
    ao_escolher: Rc<dyn Fn()>,
}

impl AcaoMenu {
    pub fn nova(rotulo: &str, ao_escolher: impl Fn() + 'static) -> Self {
        Self {
            rotulo: rotulo.to_string(),
            perigosa: false,
            ao_escolher: Rc::new(ao_escolher),
        }
    }

    /// A opção que apaga ou desfaz algo (texto vermelho). Quem usa ainda confirma com `dialogos::confirmar`.
    pub fn perigosa(rotulo: &str, ao_escolher: impl Fn() + 'static) -> Self {
        Self {
            perigosa: true,
            ..Self::nova(rotulo, ao_escolher)
        }
    }
}

/// O botão "⋯" que abre as opções de uma linha. `dica` é a dica e o rótulo para leitor de tela ("Mais ações").
/// O menu fecha antes de a opção rodar; quem usa o põe com `linha.add_suffix(&menu)`.
pub fn menu_da_linha(dica: &str, acoes: Vec<AcaoMenu>) -> gtk::MenuButton {
    let menu = gtk::MenuButton::new();
    menu.set_icon_name("view-more-symbolic");
    menu.set_valign(gtk::Align::Center);
    menu.add_css_class("flat");
    menu.set_tooltip_text(Some(dica));
    menu.update_property(&[gtk::accessible::Property::Label(dica)]);
    let popover = gtk::Popover::new();
    let caixa = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for acao in acoes {
        let item = gtk::Button::with_label(&acao.rotulo);
        item.add_css_class("flat");
        item.add_css_class("clip-menu-item");
        if acao.perigosa {
            item.add_css_class("perigo");
        }
        if let Some(rotulo) = item.child().and_downcast::<gtk::Label>() {
            rotulo.set_xalign(0.0);
        }
        let (popover, ao_escolher) = (popover.clone(), acao.ao_escolher);
        item.connect_clicked(move |_| {
            popover.popdown();
            ao_escolher();
        });
        caixa.append(&item);
    }
    popover.set_child(Some(&caixa));
    menu.set_popover(Some(&popover));
    menu
}

/// Linha com selos à direita ("Experimental", "Falta entrar").
pub fn linha_com_selos(titulo: &str, subtitulo: &str, selos: &[gtk::Label]) -> adw::ActionRow {
    let linha = linha_info(titulo, subtitulo);
    for selo in selos {
        linha.add_suffix(selo);
    }
    linha
}

/// Linha que abre outra tela do painel.
pub fn linha_link(titulo: &str, subtitulo: &str, destino: Destino) -> adw::ActionRow {
    linha_link_resumo(titulo, subtitulo, destino, String::new)
}

/// Linha que abre outra tela e mostra um resumo do estado dela ("Desligada", "3 regras"), refeito toda vez que
/// a linha reaparece (quem muda a tela de destino e volta vê o valor novo).
pub fn linha_link_resumo(
    titulo: &str,
    subtitulo: &str,
    destino: Destino,
    resumo: impl Fn() -> String + 'static,
) -> adw::ActionRow {
    let linha = linha_info(titulo, subtitulo);
    let rotulo_resumo = gtk::Label::new(None);
    rotulo_resumo.add_css_class("clip-resumo");
    rotulo_resumo.set_valign(gtk::Align::Center);
    let atualizar = {
        let rotulo = rotulo_resumo.clone();
        move || {
            let texto = resumo();
            rotulo.set_visible(!texto.is_empty());
            rotulo.set_text(&texto);
        }
    };
    atualizar();
    linha.connect_map(move |_| atualizar());
    linha.add_suffix(&rotulo_resumo);
    linha.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    linha.set_activatable(true);
    linha.connect_activated(move |_| nav::ir_para(destino));
    linha
}
