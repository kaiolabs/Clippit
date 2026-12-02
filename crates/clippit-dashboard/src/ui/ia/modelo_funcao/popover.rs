//! O menu que o botão do modelo abre: o padrão, os modelos do computador, o modelo de nuvem em uso, o mesmo modelo
//! de outra função e os caminhos para escolher outro (nuvem, arquivo, baixar). Se o modelo é de nuvem e aceita
//! níveis de esforço, as pílulas ficam no pé do menu.

use super::dados::{secoes, Funcao, Menu, Opcao, Outra, Secao, FUNCOES};
use super::esforco as pilulas;
use super::{aplicar, Contexto};
use crate::ui::conf;
use crate::ui::esforco as niveis_de_esforco;
use crate::ui::ia_ref::parse_referencia_nuvem;
use crate::ui::kit::arquivos::{escolher_arquivo, Filtro};
use crate::ui::kit::nav::{self, Destino};
use crate::ui::provedores;
use gtk::prelude::*;
use rust_i18n::t;
use serde_json::Value;
use std::rc::Rc;

/// Largura do menu, em pixels: cabe "Mesmo modelo de: Assistente de resposta" e o detalhe embaixo dele.
const LARGURA_MENU: i32 = 360;
/// Altura máxima da lista de opções; passando disso ela rola e o pé do menu (as ações e o esforço) continua à vista.
const ALTURA_MAXIMA_LISTA: i32 = 340;
/// Largura do ✓ de uma opção mais o espaço até o nome: as ações do pé do menu recuam isto para alinhar com os nomes.
const RECUO_DO_NOME: i32 = 24;

/// O menu pronto para o `MenuButton` do modelo de `funcao`. Fechar é só `popdown`; as escolhas fecham o menu antes
/// de fazer o que pedem.
pub fn montar(ctx: &Rc<Contexto>, funcao: Funcao, origem: &gtk::MenuButton) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let fraco = popover.downgrade();
    let fechar: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(p) = fraco.upgrade() {
            p.popdown();
        }
    });
    popover.set_child(Some(&corpo(ctx, funcao, origem.upcast_ref(), fechar)));
    popover
}

/// O conteúdo do menu, sem o popover (a tela de QA o desenha dentro de uma janela, porque um popover é outra
/// superfície e não sai na imagem). `ancora` é o botão do modelo: serve de pai para as janelas que as ações abrem.
pub fn corpo(
    ctx: &Rc<Contexto>,
    funcao: Funcao,
    ancora: &gtk::Widget,
    fechar: Rc<dyn Fn()>,
) -> gtk::Box {
    let raiz = gtk::Box::new(gtk::Orientation::Vertical, 4);
    raiz.set_margin_top(10);
    raiz.set_margin_bottom(10);
    raiz.set_margin_start(8);
    raiz.set_margin_end(8);
    raiz.set_size_request(LARGURA_MENU, -1);

    let titulo = gtk::Label::new(Some(&t!("dash.ia.modelo_titulo", funcao = funcao.titulo())));
    titulo.add_css_class("clip-nome");
    titulo.set_xalign(0.0);
    titulo.set_margin_start(10);
    titulo.set_margin_bottom(4);
    raiz.append(&titulo);

    let lista = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let rolagem = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .propagate_natural_height(true)
        .max_content_height(ALTURA_MAXIMA_LISTA)
        .child(&lista)
        .build();
    raiz.append(&rolagem);
    preencher(&lista, ctx, funcao, &fechar);
    if ctx.dados().is_none() {
        // Os modelos do computador ainda estão sendo procurados: a lista é refeita quando a resposta chega.
        ctx.com_dados_dos_modelos({
            let (lista, ctx, fechar) = (lista.clone(), ctx.clone(), fechar.clone());
            move || preencher(&lista, &ctx, funcao, &fechar)
        });
    }

    raiz.append(&separador());
    raiz.append(&acao(&t!("dash.ia.modelo_escolher_nuvem"), {
        let (ctx, ancora, fechar) = (ctx.clone(), ancora.clone(), fechar.clone());
        move || {
            fechar();
            let janela = ancora.root().and_downcast::<gtk::Window>();
            let ctx = ctx.clone();
            provedores::escolher_modelo_nuvem(
                janela,
                Some(funcao.id),
                Rc::new(move |gravou| {
                    if gravou {
                        ctx.atualizar_todas();
                    }
                }),
            );
        }
    }));
    raiz.append(&acao(&t!("dash.ia.modelo_escolher_arquivo"), {
        let (ctx, ancora, fechar) = (ctx.clone(), ancora.clone(), fechar.clone());
        move || {
            fechar();
            let ctx = ctx.clone();
            escolher_arquivo(
                &ancora,
                &t!("dash.modelos.escolher_gguf_titulo"),
                Some(Filtro {
                    nome: &t!("dash.modelos.filtro_gguf"),
                    padroes: &["*.gguf"],
                }),
                move |caminho| aplicar(&ctx, funcao, &caminho.to_string_lossy(), None),
            );
        }
    }));
    raiz.append(&acao(&t!("dash.ia.modelo_baixar"), {
        let fechar = fechar.clone();
        move || {
            fechar();
            nav::ir_para(Destino::IaModelos);
        }
    }));

    if let Some(bloco) = bloco_do_esforco(ctx, funcao) {
        raiz.append(&separador());
        raiz.append(&bloco);
    }
    raiz
}

/// As pílulas de esforço do modelo de nuvem que a função usa agora, se ele tem níveis conhecidos.
fn bloco_do_esforco(ctx: &Rc<Contexto>, funcao: Funcao) -> Option<gtk::Box> {
    let valor = conf::get(funcao.chave_modelo).unwrap_or_default();
    let (provedor, modelo) = parse_referencia_nuvem(valor.trim())?;
    let niveis = niveis_de_esforco::niveis_guardados(provedor, modelo);
    if niveis.is_empty() {
        return None;
    }
    let guardado = conf::get(&funcao.chave_esforco())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    let ctx = ctx.clone();
    Some(pilulas::secao(
        &niveis,
        guardado.as_deref(),
        funcao.chave_esforco(),
        Rc::new(move || ctx.atualizar_todas()),
    ))
}

/// Refaz a lista de opções com o que está gravado agora e com o que já se sabe dos modelos do computador.
fn preencher(lista: &gtk::Box, ctx: &Rc<Contexto>, funcao: Funcao, fechar: &Rc<dyn Fn()>) {
    while let Some(filho) = lista.first_child() {
        lista.remove(&filho);
    }
    let dados = ctx.dados();
    let atual = conf::get(funcao.chave_modelo).unwrap_or_default();
    let casa = dirs::home_dir()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let outras: Vec<Outra> = FUNCOES
        .iter()
        .filter(|o| o.id != funcao.id)
        .map(|o| Outra {
            id: o.id,
            valor: conf::get(o.chave_modelo).unwrap_or_default(),
            nivel: conf::get(&o.chave_esforco()),
        })
        .collect();
    let rapido = ctx.rapido_por_provedor();
    let menu = Menu {
        funcao: &funcao,
        atual: &atual,
        casa: &casa,
        dados: dados.as_ref(),
        rapido: &rapido,
        outras: &outras,
        usa_cpu: usa_cpu(dados.as_ref()),
    };
    let procurando = dados.is_none();
    for secao in secoes(&menu) {
        montar_secao(lista, &secao, procurando, ctx, funcao, fechar);
    }
}

/// O computador roda os modelos no processador: não há placa de vídeo ou o painel manda usar o processador.
fn usa_cpu(dados: Option<&Value>) -> bool {
    conf::get("device").as_deref() == Some("cpu")
        || dados.is_some_and(|d| d["placas"].as_array().is_some_and(|p| p.is_empty()))
}

fn montar_secao(
    lista: &gtk::Box,
    secao: &Secao,
    procurando: bool,
    ctx: &Rc<Contexto>,
    funcao: Funcao,
    fechar: &Rc<dyn Fn()>,
) {
    if let Some(titulo) = &secao.titulo {
        let legenda = gtk::Label::new(Some(titulo));
        legenda.add_css_class("clip-modelo-secao");
        legenda.set_xalign(0.0);
        lista.append(&legenda);
    }
    if secao.opcoes.is_empty() {
        let aviso = match (&secao.vazio, procurando && secao.titulo.is_some()) {
            (Some(texto), _) => Some(texto.clone()),
            (None, true) => Some(t!("dash.ia.modelo_procurando").to_string()),
            _ => None,
        };
        if let Some(texto) = aviso {
            let rotulo = gtk::Label::new(Some(&texto));
            rotulo.add_css_class("clip-muted");
            rotulo.set_xalign(0.0);
            rotulo.set_margin_start(10);
            rotulo.set_margin_top(4);
            rotulo.set_margin_bottom(4);
            lista.append(&rotulo);
        }
        return;
    }
    for opcao in &secao.opcoes {
        let (ctx, fechar, valor, esforco_de) = (
            ctx.clone(),
            fechar.clone(),
            opcao.valor.clone(),
            opcao.esforco_de,
        );
        lista.append(&item(opcao, move || {
            fechar();
            aplicar(&ctx, funcao, &valor, esforco_de);
        }));
    }
}

/// Uma opção: o ✓ do que está em uso, o nome, um texto curto à direita (o tamanho, de onde vem) e, quando a opção
/// precisa de explicação, uma frase embaixo do nome.
fn item(opcao: &Opcao, ao_escolher: impl Fn() + 'static) -> gtk::Button {
    let botao = gtk::Button::new();
    botao.add_css_class("flat");
    botao.add_css_class("clip-modelo-item");
    let linha = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let marca = gtk::Image::from_icon_name("object-select-symbolic");
    marca.add_css_class("clip-modelo-marca");
    marca.set_valign(gtk::Align::Center);
    marca.set_opacity(if opcao.marcada { 1.0 } else { 0.0 });
    linha.append(&marca);
    let coluna = gtk::Box::new(gtk::Orientation::Vertical, 1);
    coluna.set_hexpand(true);
    let topo = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let titulo = texto(&opcao.titulo, "clip-modelo-item-titulo", 0.0);
    titulo.set_hexpand(true);
    topo.append(&titulo);
    let mut nome_acessivel = opcao.titulo.clone();
    if let Some(lateral) = &opcao.lateral {
        topo.append(&texto(lateral, "clip-modelo-item-detalhe", 1.0));
        nome_acessivel = format!("{nome_acessivel}, {lateral}");
    }
    coluna.append(&topo);
    if let Some(detalhe) = &opcao.detalhe {
        coluna.append(&texto(detalhe, "clip-modelo-item-detalhe", 0.0));
        nome_acessivel = format!("{nome_acessivel}, {detalhe}");
    }
    linha.append(&coluna);
    botao.set_child(Some(&linha));
    botao.update_property(&[gtk::accessible::Property::Label(&nome_acessivel)]);
    botao.update_state(&[gtk::accessible::State::Pressed(if opcao.marcada {
        gtk::AccessibleTristate::True
    } else {
        gtk::AccessibleTristate::False
    })]);
    botao.connect_clicked(move |_| ao_escolher());
    botao
}

/// Uma linha de texto do menu, cortada com "…" no fim quando não cabe.
fn texto(conteudo: &str, classe: &str, alinhamento: f32) -> gtk::Label {
    let rotulo = gtk::Label::new(Some(conteudo));
    rotulo.add_css_class(classe);
    rotulo.set_xalign(alinhamento);
    rotulo.set_ellipsize(gtk::pango::EllipsizeMode::End);
    rotulo
}

/// Um caminho para escolher outra coisa ("Escolher arquivo…"): uma linha de texto, recuada como os nomes.
fn acao(rotulo: &str, ao_clicar: impl Fn() + 'static) -> gtk::Button {
    let botao = gtk::Button::new();
    botao.add_css_class("flat");
    botao.add_css_class("clip-modelo-item");
    let conteudo = texto(rotulo, "clip-modelo-item-titulo", 0.0);
    conteudo.set_margin_start(RECUO_DO_NOME);
    botao.set_child(Some(&conteudo));
    botao.connect_clicked(move |_| ao_clicar());
    botao
}

fn separador() -> gtk::Separator {
    let s = gtk::Separator::new(gtk::Orientation::Horizontal);
    s.set_margin_top(6);
    s.set_margin_bottom(6);
    s
}
