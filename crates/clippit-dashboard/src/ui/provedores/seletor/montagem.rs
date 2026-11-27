//! Os widgets da janela do seletor, sem lógica: a barra de cima, a faixa de estados e o rodapé.
//!
//! O que cada um faz quando alguém clica fica em `janela`.

use super::super::apresentacao::Tom;
use super::super::widgets::{botao, botao_primario, pintar_selo, selo};
use super::modelo::{Colunas, Ordem};
use super::provedor::ItemProvedor;
use gtk::prelude::*;
use gtk::{gio, glib};

/// Provedor, busca e ordem na primeira linha; os filtros e o contador na segunda.
pub struct Barra {
    pub raiz: gtk::Box,
    pub provedor: gtk::DropDown,
    pub provedores: gio::ListStore,
    pub busca: gtk::SearchEntry,
    pub ordem: gtk::DropDown,
    pub gratis: gtk::ToggleButton,
    pub tools: gtk::ToggleButton,
    pub visao: gtk::ToggleButton,
    pub contador: gtk::Label,
    pub atualizar: gtk::Button,
}

pub fn barra() -> Barra {
    let raiz = gtk::Box::new(gtk::Orientation::Vertical, 10);
    raiz.set_margin_start(16);
    raiz.set_margin_end(16);
    raiz.set_margin_top(8);
    raiz.set_margin_bottom(10);

    let primeira = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    primeira.append(&rotulo("Provedor"));
    let provedores = gio::ListStore::new::<glib::BoxedAnyObject>();
    let provedor = gtk::DropDown::new(Some(provedores.clone()), gtk::Expression::NONE);
    provedor.set_factory(Some(&fabrica_provedor(false)));
    provedor.set_list_factory(Some(&fabrica_provedor(true)));
    provedor.set_width_request(290);
    primeira.append(&provedor);

    let busca = gtk::SearchEntry::new();
    busca.add_css_class("clip-search");
    busca.set_placeholder_text(Some("Buscar por nome ou id do modelo"));
    busca.set_hexpand(true);
    primeira.append(&busca);

    primeira.append(&rotulo("Ordenar"));
    let ordem = gtk::DropDown::from_strings(&[]);
    ordem.set_width_request(170);
    definir_ordens(
        &ordem,
        &Ordem::disponiveis(Colunas::default()),
        Ordem::DaLista,
    );
    primeira.append(&ordem);
    raiz.append(&primeira);

    let segunda = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let gratis = chip("Grátis");
    let tools = chip("Com ferramentas");
    tools.set_tooltip_text(Some(
        "Modelos que sabem usar ferramentas (o chat usa para abrir janelas, ler arquivos e a área de transferência)",
    ));
    let visao = chip("Com visão");
    visao.set_tooltip_text(Some("Modelos que entendem imagens"));
    for c in [&gratis, &tools, &visao] {
        segunda.append(c);
    }
    let contador = gtk::Label::new(None);
    contador.add_css_class("clip-muted");
    contador.set_hexpand(true);
    contador.set_xalign(1.0);
    contador.set_ellipsize(gtk::pango::EllipsizeMode::End);
    segunda.append(&contador);
    let atualizar = botao("Atualizar lista");
    atualizar.set_tooltip_text(Some(
        "Busca a lista de novo no provedor. A anterior fica guardada no computador por uma hora.",
    ));
    segunda.append(&atualizar);
    raiz.append(&segunda);

    Barra {
        raiz,
        provedor,
        provedores,
        busca,
        ordem,
        gratis,
        tools,
        visao,
        contador,
        atualizar,
    }
}

/// Troca as ordens que o menu oferece, deixando `escolhida` selecionada (ou a primeira, se ela saiu).
pub fn definir_ordens(menu: &gtk::DropDown, ordens: &[Ordem], escolhida: Ordem) {
    let rotulos: Vec<&str> = ordens.iter().map(|o| o.rotulo()).collect();
    menu.set_model(Some(&gtk::StringList::new(&rotulos)));
    let posicao = ordens.iter().position(|o| *o == escolhida).unwrap_or(0);
    menu.set_selected(posicao as u32);
}

fn rotulo(texto: &str) -> gtk::Label {
    let r = gtk::Label::new(Some(texto));
    r.add_css_class("clip-muted");
    r
}

/// Um filtro em pílula. Nasce escondido: só aparece quando a lista do provedor tem o dado que ele filtra.
fn chip(texto: &str) -> gtk::ToggleButton {
    let c = gtk::ToggleButton::with_label(texto);
    c.add_css_class("clip-chip");
    c.set_valign(gtk::Align::Center);
    c.set_visible(false);
    c
}

/// O provedor no menu: nome e o selo de estado. Na lista que abre, o selecionado leva um visto.
fn fabrica_provedor(na_lista: bool) -> gtk::SignalListItemFactory {
    let fabrica = gtk::SignalListItemFactory::new();
    fabrica.connect_setup(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let nome = gtk::Label::new(None);
        nome.set_xalign(0.0);
        nome.set_hexpand(true);
        nome.set_ellipsize(gtk::pango::EllipsizeMode::End);
        caixa.append(&nome);
        caixa.append(&selo("", Tom::Neutro));
        if na_lista {
            caixa.append(&gtk::Image::from_icon_name("object-select-symbolic"));
        }
        item.set_child(Some(&caixa));
    });
    fabrica.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let (Some(obj), Some(caixa)) = (
            item.item().and_downcast::<glib::BoxedAnyObject>(),
            item.child().and_downcast::<gtk::Box>(),
        ) else {
            return;
        };
        let p = obj.borrow::<ItemProvedor>();
        let nome = caixa.first_child().and_downcast::<gtk::Label>();
        let estado = nome
            .as_ref()
            .and_then(|n| n.next_sibling())
            .and_downcast::<gtk::Label>();
        if let Some(nome) = nome {
            nome.set_text(&p.nome);
        }
        if let Some(estado) = estado {
            pintar_selo(&estado, p.estado, p.tom);
        }
        if na_lista {
            if let Some(visto) = caixa.last_child() {
                visto.set_opacity(if item.is_selected() { 1.0 } else { 0.0 });
            }
        }
    });
    fabrica
}

/// A faixa que substitui a lista: carregando, erro ou nenhum resultado.
pub struct Estados {
    pub carregando: gtk::Box,
    pub texto_carregando: gtk::Label,
    pub mensagem: gtk::Box,
    pub titulo: gtk::Label,
    pub texto: gtk::Label,
    pub tentar: gtk::Button,
    pub limpar: gtk::Button,
}

pub fn estados() -> Estados {
    let carregando = gtk::Box::new(gtk::Orientation::Vertical, 12);
    carregando.set_halign(gtk::Align::Center);
    carregando.set_valign(gtk::Align::Center);
    let giro = gtk::Spinner::new();
    giro.set_size_request(24, 24);
    giro.start();
    let texto_carregando = gtk::Label::new(None);
    texto_carregando.add_css_class("clip-muted");
    carregando.append(&giro);
    carregando.append(&texto_carregando);

    let mensagem = gtk::Box::new(gtk::Orientation::Vertical, 8);
    mensagem.set_halign(gtk::Align::Center);
    mensagem.set_valign(gtk::Align::Center);
    mensagem.set_margin_start(32);
    mensagem.set_margin_end(32);
    let titulo = gtk::Label::new(None);
    titulo.add_css_class("clip-titulo");
    titulo.set_justify(gtk::Justification::Center);
    titulo.set_wrap(true);
    let texto = gtk::Label::new(None);
    texto.add_css_class("clip-muted");
    texto.set_justify(gtk::Justification::Center);
    texto.set_wrap(true);
    texto.set_max_width_chars(52);
    let botoes = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    botoes.set_halign(gtk::Align::Center);
    botoes.set_margin_top(8);
    let tentar = botao("Tentar de novo");
    let limpar = botao("Limpar filtros");
    botoes.append(&tentar);
    botoes.append(&limpar);
    mensagem.append(&titulo);
    mensagem.append(&texto);
    mensagem.append(&botoes);

    Estados {
        carregando,
        texto_carregando,
        mensagem,
        titulo,
        texto,
        tentar,
        limpar,
    }
}

/// Em qual tarefa usar o modelo, o que ela usa hoje e os botões.
pub struct Rodape {
    pub raiz: gtk::Box,
    pub tarefa: gtk::DropDown,
    pub atual: gtk::Label,
    pub cancelar: gtk::Button,
    pub usar: gtk::Button,
}

pub fn rodape() -> Rodape {
    let raiz = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    raiz.add_css_class("clip-rodape");

    let tarefa = gtk::DropDown::from_strings(&[]);
    tarefa.set_width_request(210);
    let atual = gtk::Label::new(None);
    atual.add_css_class("clip-muted");
    atual.set_xalign(0.0);
    atual.set_hexpand(true);
    atual.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    let cancelar = botao("Cancelar");
    let usar = botao_primario("Usar este modelo");
    usar.set_sensitive(false);

    raiz.append(&rotulo("Usar em"));
    raiz.append(&tarefa);
    raiz.append(&atual);
    raiz.append(&cancelar);
    raiz.append(&usar);
    Rodape {
        raiz,
        tarefa,
        atual,
        cancelar,
        usar,
    }
}
