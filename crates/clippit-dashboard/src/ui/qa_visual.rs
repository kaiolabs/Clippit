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
//!
//! O teste liga o GTK sem animações e com 96 dpi por conta própria (`preparar_gtk`), e confere por código as duas
//! coisas que a imagem não garante: toda linha dentro de um grupo e a barra lateral na seção certa. Se achar
//! problema, falha no fim, depois de gravar todas as imagens.

use super::kit::nav::{self, Destino};
use super::style;
use adw::prelude::*;
use gtk::{glib, graphene};
use libadwaita as adw;
use std::time::{Duration, Instant};

/// Toda tela que o painel tem, com o nome que vai no arquivo.
const TELAS: [(&str, Destino); 21] = [
    ("geral", Destino::Geral),
    ("atalhos", Destino::Atalhos),
    ("atalhos-lancador", Destino::AtalhosLancador),
    ("atalhos-fixas", Destino::AtalhosFixas),
    ("privacidade", Destino::Privacidade),
    ("privacidade-regras", Destino::PrivacidadeRegras),
    ("privacidade-cofre", Destino::PrivacidadeCofre),
    ("privacidade-apps", Destino::PrivacidadeApps),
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

/// A rolagem principal da tela aberta: entre as visíveis, a de conteúdo mais alto (a barra lateral é bem mais baixa).
fn rolagem_da_tela(janela: &adw::Window) -> Option<gtk::ScrolledWindow> {
    fn juntar(w: &gtk::Widget, achadas: &mut Vec<gtk::ScrolledWindow>) {
        if let Some(r) = w.downcast_ref::<gtk::ScrolledWindow>() {
            if r.is_mapped() {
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
    achadas
        .into_iter()
        .max_by_key(|r| r.vadjustment().upper() as i64)
}

/// Avisa de toda linha (`AdwPreferencesRow`: ação, interruptor, escolha, campo…) que está fora de um grupo: sem o
/// grupo ela fica sem o cartão de fundo e sem o espaçamento do painel. Devolve quantas achou.
fn conferir_linhas_em_grupos(janela: &adw::Window, nome: &str) -> usize {
    fn percorrer(w: &gtk::Widget, nome: &str, achadas: &mut usize) {
        let na_barra_lateral = w
            .ancestor(gtk::ListBox::static_type())
            .is_some_and(|l| l.has_css_class("clip-sidebar"));
        if w.is_mapped()
            && w.is::<adw::PreferencesRow>()
            && !na_barra_lateral
            && w.ancestor(adw::PreferencesGroup::static_type()).is_none()
        {
            let titulo = w
                .downcast_ref::<adw::PreferencesRow>()
                .map(|r| r.title().to_string())
                .unwrap_or_default();
            println!("qa_visual: LINHA FORA DE GRUPO em {nome}: \"{titulo}\"");
            *achadas += 1;
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            percorrer(&f, nome, achadas);
            filho = f.next_sibling();
        }
    }
    let mut achadas = 0;
    percorrer(janela.upcast_ref(), nome, &mut achadas);
    achadas
}

/// Avisa se a linha escolhida na barra lateral não é a da seção da tela aberta (a das subpáginas é a da seção
/// delas). Confere o estado do GTK, não a imagem. Devolve quantas achou errada (0 ou 1).
fn conferir_barra_lateral(janela: &adw::Window, nome: &str, destino: Destino) -> usize {
    fn achar(w: &gtk::Widget) -> Option<gtk::ListBox> {
        if let Some(lista) = w.downcast_ref::<gtk::ListBox>() {
            if lista.has_css_class("clip-sidebar") {
                return Some(lista.clone());
            }
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            if let Some(lista) = achar(&f) {
                return Some(lista);
            }
            filho = f.next_sibling();
        }
        None
    }
    let esperada = super::shell::posicao_na_barra(destino).map(|p| p as i32);
    let escolhida = achar(janela.upcast_ref())
        .and_then(|lista| lista.selected_row())
        .map(|linha| linha.index());
    if escolhida == esperada {
        return 0;
    }
    println!(
        "qa_visual: BARRA LATERAL ERRADA em {nome}: esperada {esperada:?}, escolhida {escolhida:?}"
    );
    1
}

/// Deixa o GTK previsível num display sem navegador (Broadway), onde quase não saem quadros novos:
/// - sem animações: a transição do CSS ficaria parada no meio do caminho na imagem (a barra lateral com o destaque
///   da tela anterior, um botão com a cor trocada…);
/// - com a resolução de um desktop comum (96 dpi): sem ela as medidas em `sp` da libadwaita valem quase 0 e o
///   layout inteiro encolhe até o mínimo.
fn preparar_gtk() {
    if let Some(config) = gtk::Settings::default() {
        config.set_property("gtk-enable-animations", false);
        config.set_property("gtk-xft-dpi", 98_304_i32);
    }
}

/// Espera a tela terminar de medir o conteúdo. Uma página montada na hora ainda não sabe a própria altura: sem esta
/// espera a rolagem escolhida pode ser a errada ou a conta de "já chegou ao fim" sair errada, e a imagem de uma tela
/// comprida sai uma vez só, sem rolar (visto na tela das teclas fixas, em inglês).
fn esperar_altura_estavel(janela: &adw::Window) {
    let mut anterior = -1_i64;
    for _ in 0..12 {
        bombear(250);
        let atual = rolagem_da_tela(janela).map_or(0, |r| r.vadjustment().upper() as i64);
        if atual == anterior {
            return;
        }
        anterior = atual;
    }
}

/// Grava a tela de cima até embaixo: um arquivo por "página" de rolagem (`nome.png`, `nome-2.png`…).
pub(crate) fn salvar_tela(janela: &adw::Window, pasta: &str, prefixo: &str, nome: &str) {
    esperar_altura_estavel(janela);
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
    preparar_gtk();
    clippit_core::set_language(&idioma);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    style::install();

    let janela = adw::Window::builder()
        .default_width(medida("CLIPPIT_QA_LARGURA", 1120))
        .default_height(medida("CLIPPIT_QA_ALTURA", 800))
        .content(&super::create_content())
        .build();
    // Como na janela de verdade (main.rs): sem a classe, as 85 regras `window.clippit-dashboard …` do CSS não valem.
    janela.add_css_class("clippit-dashboard");
    janela.present();
    bombear(1500);

    let mut soltas = 0;
    let mut barras_erradas = 0;
    for (nome, destino) in TELAS {
        nav::ir_para(destino);
        // Medir e desenhar a tela nova leva um tempo, ainda mais a primeira vez (a página é montada na hora).
        bombear(900);
        soltas += conferir_linhas_em_grupos(&janela, nome);
        barras_erradas += conferir_barra_lateral(&janela, nome, destino);
        salvar_tela(&janela, &pasta, &prefixo, nome);
    }
    println!("qa_visual: linhas fora de grupo: {soltas}");
    println!("qa_visual: barras laterais erradas: {barras_erradas}");

    // Janelas fora do painel precisam do mesmo processo (o GTK só aceita uma thread), então desenham aqui.
    let (largura, altura) = (
        medida("CLIPPIT_QA_LARGURA", 1120),
        medida("CLIPPIT_QA_ALTURA", 800),
    );
    super::provedores::seletor::qa_visual::desenhar(&pasta, &prefixo, largura, altura);
    super::cofre::qa::desenhar(&pasta, &prefixo, largura, altura);
    super::provedores::qa_visual::desenhar_nuvem(&janela, &pasta, &prefixo, largura, altura);
    super::ia::desenhar_qa(&pasta, &prefixo, largura, altura);
    super::corretor::cenas_qa::desenhar(&janela, &pasta, &prefixo, largura, altura);

    // Só depois de gravar tudo: quem olha as imagens precisa delas inclusive quando algo está errado.
    assert_eq!(
        soltas + barras_erradas,
        0,
        "o QA visual achou problemas (veja as linhas \"qa_visual:\" acima)"
    );
}
