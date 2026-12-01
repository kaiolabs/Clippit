//! QA visual do painel: desenha cada tela em PNG para olhar o resultado sem abrir a janela de verdade.
//!
//! Não roda no `cargo test` normal (precisa de um display; o Broadway serve, sem navegador). Roda a partir de um
//! ambiente isolado, com HOME/XDG falsos e `CLIPPIT_IPC_PATH` próprio, para não tocar na configuração nem no
//! daemon de verdade:
//!
//! ```text
//! CLIPPIT_QA_DIR=/tmp/qa CLIPPIT_QA_IDIOMA=pt \
//!   <executável de teste> qa_visual --ignored --test-threads=1
//! ```
//!
//! `CLIPPIT_QA_LARGURA` e `CLIPPIT_QA_ALTURA` mudam o tamanho da janela (padrão 1120×800, o da janela real; o
//! Broadway sem navegador limita a 1024×768) e `CLIPPIT_QA_ROTULO` entra no nome dos arquivos (`pt-estreito-geral.png`).

use super::kit::nav::{self, Destino};
use super::style;
use adw::prelude::*;
use gtk::{glib, graphene};
use libadwaita as adw;
use std::time::{Duration, Instant};

/// Toda tela que o painel tem, com o nome que vai no arquivo.
const TELAS: [(&str, Destino); 19] = [
    ("geral", Destino::Geral),
    ("atalhos", Destino::Atalhos),
    ("atalhos-lancador", Destino::AtalhosLancador),
    ("privacidade", Destino::Privacidade),
    ("privacidade-regras", Destino::PrivacidadeRegras),
    ("privacidade-cofre", Destino::PrivacidadeCofre),
    ("escrita", Destino::Escrita),
    ("escrita-selo", Destino::EscritaSelo),
    ("escrita-apps", Destino::EscritaApps),
    ("escrita-desempenho", Destino::EscritaDesempenho),
    ("escrita-qualidade", Destino::EscritaQualidade),
    ("ia", Destino::Ia),
    ("ia-modelos", Destino::IaModelos),
    ("ia-nuvem", Destino::IaNuvem),
    ("ia-assistente", Destino::IaAssistente),
    ("ia-documentos", Destino::IaDocumentos),
    ("ia-agentes", Destino::IaAgentes),
    ("lancador", Destino::Lancador),
    ("lancador-guia", Destino::LancadorGuia),
];

/// Deixa o GTK trabalhar por `ms`: estilo, medidas, desenho e as respostas que chegam de outras threads.
/// (Aberto ao crate para que janelas fora do painel, como o seletor de modelos, tenham o seu próprio teste de QA.)
pub(crate) fn bombear(ms: u64) {
    let contexto = glib::MainContext::default();
    let fim = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < fim {
        while contexto.iteration(false) {}
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Grava a janela como está agora. Devolve `false` se ela não desenhou nada (acontece enquanto uma tela ainda
/// está se montando); quem chama tenta de novo depois de esperar mais um pouco.
pub(crate) fn salvar(janela: &adw::Window, caminho: &str) -> bool {
    let desenho = gtk::WidgetPaintable::new(Some(janela));
    let instantaneo = gtk::Snapshot::new();
    desenho.snapshot(
        &instantaneo,
        f64::from(janela.width()),
        f64::from(janela.height()),
    );
    let Some(no) = instantaneo.to_node() else {
        return false;
    };
    let renderizador = janela
        .native()
        .and_then(|n| n.renderer())
        .expect("a janela não tem renderizador");
    let textura = renderizador.render_texture(&no, None::<&graphene::Rect>);
    textura
        .save_to_png(caminho)
        .unwrap_or_else(|e| panic!("não gravou {caminho}: {e}"));
    true
}

/// A rolagem principal da tela aberta: a maior rolagem visível que não é a da barra lateral.
fn rolagem_da_tela(janela: &adw::Window) -> Option<gtk::ScrolledWindow> {
    fn juntar(w: &gtk::Widget, achadas: &mut Vec<gtk::ScrolledWindow>) {
        if let Some(r) = w.downcast_ref::<gtk::ScrolledWindow>() {
            if r.is_mapped() && !r.child().is_some_and(|c| c.has_css_class("clip-sidebar")) {
                achadas.push(r.clone());
            }
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            juntar(&f, achadas);
            filho = f.next_sibling();
        }
    }
    let mut achadas = Vec::new();
    juntar(janela.upcast_ref(), &mut achadas);
    achadas.into_iter().max_by_key(|r| r.height())
}

/// Grava a tela de cima até embaixo: um arquivo por "página" de rolagem (`nome.png`, `nome-2.png`…).
fn salvar_tela(janela: &adw::Window, pasta: &str, prefixo: &str, nome: &str) {
    let rolagem = rolagem_da_tela(janela);
    if let Some(r) = &rolagem {
        r.vadjustment().set_value(0.0);
        bombear(150);
    }
    for parte in 1..=8 {
        let sufixo = if parte == 1 {
            String::new()
        } else {
            format!("-{parte}")
        };
        let arquivo = format!("{pasta}/{prefixo}-{nome}{sufixo}.png");
        let mut gravou = salvar(janela, &arquivo);
        for _ in 0..3 {
            if gravou {
                break;
            }
            bombear(800);
            gravou = salvar(janela, &arquivo);
        }
        if !gravou {
            println!("qa_visual: SEM DESENHO {arquivo}");
            return;
        }
        println!("qa_visual: {arquivo}");
        let Some(r) = &rolagem else { return };
        let ajuste = r.vadjustment();
        let fim = ajuste.upper() - ajuste.page_size();
        if ajuste.value() >= fim - 1.0 {
            return;
        }
        // Rola quase uma página, deixando uma faixa repetida para dar para ligar uma imagem na outra.
        ajuste.set_value((ajuste.value() + ajuste.page_size() - 90.0).min(fim));
        bombear(250);
    }
}

#[test]
#[ignore = "precisa de display (Broadway, X11 ou Wayland); veja o topo do arquivo"]
fn qa_visual() {
    let pasta = std::env::var("CLIPPIT_QA_DIR").expect("defina CLIPPIT_QA_DIR");
    let idioma = std::env::var("CLIPPIT_QA_IDIOMA").unwrap_or_else(|_| "pt".into());
    let prefixo = match std::env::var("CLIPPIT_QA_ROTULO") {
        Ok(rotulo) if !rotulo.is_empty() => format!("{idioma}-{rotulo}"),
        _ => idioma.clone(),
    };
    let medida = |nome: &str, padrao: i32| {
        std::env::var(nome)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(padrao)
    };
    std::fs::create_dir_all(&pasta).expect("criar a pasta de saída");

    adw::init().expect("libadwaita");
    clippit_core::set_language(&idioma);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    style::install();

    let janela = adw::Window::builder()
        .default_width(medida("CLIPPIT_QA_LARGURA", 1120))
        .default_height(medida("CLIPPIT_QA_ALTURA", 800))
        .content(&super::create_content())
        .build();
    janela.present();
    bombear(1500);

    for (nome, destino) in TELAS {
        nav::ir_para(destino);
        // A animação de empilhar a subpágina dura ~250 ms; o resto é medir e desenhar.
        bombear(900);
        salvar_tela(&janela, &pasta, &prefixo, nome);
    }

    // Janelas fora do painel precisam do mesmo processo (o GTK só aceita uma thread), então desenham aqui.
    super::provedores::seletor::qa_visual::desenhar(
        &pasta,
        &prefixo,
        medida("CLIPPIT_QA_LARGURA", 1120),
        medida("CLIPPIT_QA_ALTURA", 800),
    );
}
