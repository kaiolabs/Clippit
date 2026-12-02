//! QA da interface da captura num display de verdade: o fluxo completo do editor (escolher ferramenta,
//! desenhar com o mouse, digitar texto, desfazer, copiar o recorte) com conferência por código e uma imagem
//! PNG de cada tela para olhar o resultado sem abrir a janela.
//!
//! Não roda no `cargo test` normal: precisa de um display (o Broadway serve, sem navegador). O jeito de rodar é
//! `scripts/tests/qa-captura.sh`: ele monta o ambiente isolado (HOME e XDG falsos, servidor Broadway próprio,
//! variáveis limpas, sem Wayland), roda em português e em inglês, em escala 1 e 2, e deixa as imagens em
//! `target/qa-captura/`. O CI também roda esse script. À mão, de um ambiente isolado:
//!
//! ```text
//! CLIPPIT_QA_DIR=/tmp/qa-captura CLIPPIT_QA_IDIOMA=pt CLIPPIT_QA_AVISOS_FATAIS=1 \
//!   <executável de teste> ui::qa_visual::qa_captura --exact --ignored --test-threads=1 --nocapture
//! ```
//!
//! A imagem de fundo é uma "tela" desenhada aqui mesmo, com texto, uma tabela e um gráfico, para que o
//! marca-texto, o mosaico e as setas apareçam sobre algo parecido com o uso de verdade. `CLIPPIT_QA_ESCALA`
//! (padrão 1) faz a imagem ter mais pixels que a janela, como numa tela HiDPI.

use super::edicao::cursor_do_ponteiro;
use super::ferramentas::BarraFerramentas;
use super::{Entrada, Modo, Sessao};
use crate::anotacao::{Anotacao, Cor, Ferramenta};
use crate::captura::Quadro;
use crate::estilo;
use crate::geometria::{Ponto, Retangulo};
use clippit_core::config::CapturaConfig;
use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) const LARGURA: f64 = 960.0;
pub(super) const ALTURA: f64 = 600.0;

pub(super) fn bombear(ms: u64) {
    let contexto = glib::MainContext::default();
    let fim = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < fim {
        while contexto.iteration(false) {}
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Sem animações e com 96 dpi: o GTK fica previsível num display sem navegador.
fn preparar_gtk() {
    if let Some(config) = gtk::Settings::default() {
        config.set_property("gtk-enable-animations", false);
        config.set_property("gtk-xft-dpi", 98_304_i32);
    }
}

fn fonte_da_tela(tamanho: f64, negrito: bool) -> pango::FontDescription {
    let mut fonte = pango::FontDescription::new();
    fonte.set_family("Inter, Cantarell, Noto Sans, DejaVu Sans, Sans");
    fonte.set_absolute_size(tamanho * f64::from(pango::SCALE));
    if negrito {
        fonte.set_weight(pango::Weight::Bold);
    }
    fonte
}

/// O tamanho que um texto ocupa na tela de exemplo (pixels lógicos): para o QA desenhar caixas de OCR que
/// batem com o que está desenhado.
pub(super) fn medir(texto: &str, tamanho: f64) -> (f64, f64) {
    let superficie = cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 1).expect("superfície");
    let cr = cairo::Context::new(&superficie).expect("contexto");
    let layout = pangocairo::functions::create_layout(&cr);
    layout.set_font_description(Some(&fonte_da_tela(tamanho, false)));
    layout.set_text(texto);
    let (largura, altura) = layout.pixel_size();
    (f64::from(largura), f64::from(altura))
}

fn escreve(
    cr: &cairo::Context,
    x: f64,
    y: f64,
    tamanho: f64,
    negrito: bool,
    cor: (f64, f64, f64),
    texto: &str,
) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(&fonte_da_tela(tamanho, negrito)));
    layout.set_text(texto);
    cr.set_source_rgb(cor.0, cor.1, cor.2);
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, &layout);
}

/// Onde cada linha da tabela da tela de exemplo fica (pixels lógicos).
pub(super) const PRIMEIRA_LINHA: f64 = 200.0;
pub(super) const ALTURA_DA_LINHA: f64 = 34.0;
/// Onde começa cada coluna da tabela.
pub(super) const COLUNAS: [f64; 3] = [70.0, 250.0, 480.0];
/// O que a tabela diz: (cliente, e-mail, valor).
pub(super) const LINHAS: [(&str, &str, &str); 5] = [
    ("Maria Souza", "maria.souza@exemplo.com", "R$ 1.250,00"),
    ("João Pereira", "joao.pereira@exemplo.com", "R$ 480,90"),
    ("Ana Lima", "ana.lima@exemplo.com", "R$ 2.310,00"),
    ("Carlos Dias", "carlos.dias@exemplo.com", "R$ 96,50"),
    ("Bia Nunes", "bia.nunes@exemplo.com", "R$ 760,00"),
];
/// A linha embaixo da tabela, com um CPF (válido, de exemplo): texto e posição do canto de cima.
pub(super) const LINHA_DO_CPF: (&str, f64, f64) =
    ("CPF do responsável: 529.982.247-25", 70.0, 380.0);

/// Uma "tela" de exemplo: janela clara com título, tabela com e-mails e um gráfico de barras.
pub(super) fn tela_de_exemplo(escala: f64) -> cairo::ImageSurface {
    let imagem = cairo::ImageSurface::create(
        cairo::Format::ARgb32,
        (LARGURA * escala) as i32,
        (ALTURA * escala) as i32,
    )
    .expect("superfície");
    {
        let cr = cairo::Context::new(&imagem).expect("contexto");
        cr.scale(escala, escala);
        cr.set_source_rgb(0.17, 0.18, 0.2);
        cr.paint().unwrap();
        // A janela.
        cr.set_source_rgb(0.96, 0.96, 0.97);
        cr.rectangle(40.0, 40.0, 880.0, 520.0);
        cr.fill().unwrap();
        cr.set_source_rgb(0.88, 0.88, 0.9);
        cr.rectangle(40.0, 40.0, 880.0, 38.0);
        cr.fill().unwrap();
        for (i, cor) in [(1.0, 0.37, 0.34), (1.0, 0.74, 0.18), (0.16, 0.79, 0.25)]
            .iter()
            .enumerate()
        {
            cr.set_source_rgb(cor.0, cor.1, cor.2);
            cr.arc(
                62.0 + 22.0 * i as f64,
                59.0,
                7.0,
                0.0,
                std::f64::consts::TAU,
            );
            cr.fill().unwrap();
        }
        let escuro = (0.12, 0.12, 0.14);
        escreve(
            &cr,
            70.0,
            100.0,
            26.0,
            true,
            escuro,
            "Relatório de vendas — dezembro",
        );
        escreve(
            &cr,
            70.0,
            140.0,
            15.0,
            false,
            (0.4, 0.4, 0.45),
            "Clientes com pedidos em aberto",
        );
        // Cabeçalho e linhas da tabela.
        let colunas = COLUNAS;
        for (x, titulo) in colunas.iter().zip(["Cliente", "E-mail", "Valor"]) {
            escreve(
                &cr,
                *x,
                PRIMEIRA_LINHA - 28.0,
                14.0,
                true,
                (0.35, 0.35, 0.4),
                titulo,
            );
        }
        for (i, (nome, email, valor)) in LINHAS.iter().enumerate() {
            let y = PRIMEIRA_LINHA + ALTURA_DA_LINHA * i as f64;
            if i % 2 == 0 {
                cr.set_source_rgb(0.92, 0.92, 0.94);
                cr.rectangle(60.0, y - 6.0, 540.0, ALTURA_DA_LINHA);
                cr.fill().unwrap();
            }
            escreve(&cr, colunas[0], y, 16.0, false, escuro, nome);
            escreve(&cr, colunas[1], y, 16.0, false, escuro, email);
            escreve(&cr, colunas[2], y, 16.0, false, escuro, valor);
        }
        let (texto, x, y) = LINHA_DO_CPF;
        escreve(&cr, x, y, 14.0, false, (0.3, 0.3, 0.35), texto);
        // Gráfico de barras.
        for (i, altura) in [90.0, 140.0, 70.0, 180.0, 120.0].iter().enumerate() {
            cr.set_source_rgb(0.3, 0.55, 0.95);
            cr.rectangle(640.0 + 48.0 * i as f64, 480.0 - altura, 34.0, *altura);
            cr.fill().unwrap();
        }
    }
    imagem.flush();
    imagem
}

fn nova_sessao(app: &gtk::Application, escala: f64) -> Rc<Sessao> {
    nova_sessao_com(app, escala, CapturaConfig::default())
}

pub(super) fn nova_sessao_com(
    app: &gtk::Application,
    escala: f64,
    config: CapturaConfig,
) -> Rc<Sessao> {
    let entrada = Entrada {
        quadro: Quadro {
            geometria: Retangulo::novo(0.0, 0.0, LARGURA, ALTURA),
            imagem: tela_de_exemplo(escala),
        },
        monitor: None,
    };
    Sessao::nova(app, config, vec![entrada], Modo::Janela).expect("sessão")
}

/// Grava o que o widget mostra agora. `false` se ainda não desenhou nada.
fn salvar(widget: &impl IsA<gtk::Widget>, caminho: &str) -> bool {
    let desenho = gtk::WidgetPaintable::new(Some(widget));
    let instantaneo = gtk::Snapshot::new();
    desenho.snapshot(
        &instantaneo,
        f64::from(widget.width()),
        f64::from(widget.height()),
    );
    let Some(no) = instantaneo.to_node() else {
        return false;
    };
    let Some(renderizador) = widget.native().and_then(|n| n.renderer()) else {
        return false;
    };
    let textura = renderizador.render_texture(&no, None::<&graphene::Rect>);
    textura
        .save_to_png(caminho)
        .unwrap_or_else(|e| panic!("não gravou {caminho}: {e}"));
    println!("qa_captura: {caminho}");
    true
}

pub(super) fn tirar_foto(sessao: &Sessao, pasta: &str, nome: &str) {
    bombear(250);
    let janela = sessao.janelas.borrow()[0].janela.clone();
    let arquivo = format!("{pasta}/{nome}.png");
    for _ in 0..4 {
        if salvar(&janela, &arquivo) {
            return;
        }
        bombear(500);
    }
    panic!("a janela não desenhou nada para {nome}");
}

fn achar<T: IsA<gtk::Widget>>(raiz: &gtk::Widget) -> Option<T> {
    if let Some(achado) = raiz.downcast_ref::<T>() {
        return Some(achado.clone());
    }
    let mut filho = raiz.first_child();
    while let Some(f) = filho {
        if let Some(achado) = achar::<T>(&f) {
            return Some(achado);
        }
        filho = f.next_sibling();
    }
    None
}

pub(super) fn p(x: f64, y: f64) -> Ponto {
    Ponto::novo(x, y)
}

/// Um arrasto completo com o mouse: aperta em `de`, passa por `por` e solta em `ate`.
pub(super) fn arrastar(sessao: &Rc<Sessao>, de: Ponto, por: &[Ponto], ate: Ponto, shift: bool) {
    sessao.pressionar(0, de);
    for ponto in por {
        sessao.arrastar(*ponto, shift);
    }
    sessao.arrastar(ate, shift);
    sessao.soltar(0, ate, shift);
    bombear(30);
}

pub(super) fn anotacoes(sessao: &Sessao) -> Vec<Anotacao> {
    sessao.janelas.borrow()[0].editor.anotacoes().to_vec()
}

pub(super) fn pixel_do_recorte(sessao: &Sessao, x: usize, y: usize) -> (u8, u8, u8, u8) {
    let recorte = sessao
        .recorte()
        .expect("recorte")
        .expect("deveria haver seleção");
    crate::captura::imagem::pixel(&recorte, x, y)
}

/// O que cada passo do QA precisa: o app, onde gravar as imagens, o idioma e a escala da imagem.
pub(super) struct Ambiente {
    pub app: gtk::Application,
    pub pasta: String,
    pub idioma: String,
    pub escala: f64,
}

impl Ambiente {
    pub(super) fn rotulo(&self, nome: &str) -> String {
        format!("{}-{nome}", self.idioma)
    }
}

fn ambiente() -> Ambiente {
    let pasta = std::env::var("CLIPPIT_QA_DIR").expect("defina CLIPPIT_QA_DIR");
    let idioma = std::env::var("CLIPPIT_QA_IDIOMA").unwrap_or_else(|_| "pt".into());
    let escala = std::env::var("CLIPPIT_QA_ESCALA")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    std::fs::create_dir_all(&pasta).expect("criar a pasta de saída");
    // Um aviso do GTK ("campo sem saída de foco", "tamanho negativo"…) é um defeito na nossa tela: com a
    // variável ligada, ele derruba o QA em vez de passar batido no terminal.
    if std::env::var_os("CLIPPIT_QA_AVISOS_FATAIS").is_some_and(|v| !v.is_empty()) {
        glib::log_set_always_fatal(
            glib::LogLevels::LEVEL_WARNING | glib::LogLevels::LEVEL_CRITICAL,
        );
    }
    clippit_core::set_language(&idioma);
    // O programa de verdade tem nome (o GApplication o tira do argv[0]); sem ele o seletor de arquivos reclama, ao salvar,
    // que não sabe qual aplicativo põe o arquivo na lista de recentes.
    glib::set_prgname(Some("clippit-captura-qa"));
    gtk::init().expect("GTK");
    preparar_gtk();
    estilo::instalar();
    let app = gtk::Application::builder()
        .application_id("com.clippit.CapturaQa")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE)
        .expect("registrar o app");
    Ambiente {
        app,
        pasta,
        idioma,
        escala,
    }
}

/// O GTK só aceita ser iniciado por uma thread, e cada `#[test]` roda na sua: por isso um teste só, que passa
/// pelos fluxos em sequência.
#[test]
#[ignore = "precisa de display (Broadway, X11 ou Wayland); veja o topo do arquivo"]
fn qa_captura() {
    let ambiente = ambiente();
    barras_e_cursores(&ambiente);
    fluxo_do_editor(&ambiente);
    salvar_como(&ambiente);
    super::qa_ia::fluxos_da_ia(&ambiente);
}

/// O seletor de arquivos aberto, se houver. Sem o portal (no Broadway não há) o diálogo nativo do GTK mostra o
/// `FileChooserDialog` dele como uma janela comum.
fn seletor_de_arquivos() -> Option<gtk::FileChooserDialog> {
    gtk::Window::list_toplevels()
        .into_iter()
        .find_map(|janela| janela.downcast::<gtk::FileChooserDialog>().ok())
}

fn esperar_seletor() -> gtk::FileChooserDialog {
    for _ in 0..15 {
        bombear(200);
        if let Some(seletor) = seletor_de_arquivos() {
            return seletor;
        }
    }
    panic!("o Ctrl+Shift+S não abriu o seletor de arquivos");
}

/// Salvar pelo teclado. Ctrl+Shift+S ("Salvar como"): Cancelar fecha o seletor sem gravar nada e a captura segue aberta;
/// Salvar grava o recorte num PNG, com o nome que o seletor propôs, na pasta configurada. Ctrl+S salva direto, sem
/// seletor, na mesma pasta. O PNG tem o tamanho da seleção em pixels reais (com a escala).
fn salvar_como(ambiente: &Ambiente) {
    let Ambiente {
        app, pasta, escala, ..
    } = ambiente;
    let destino = format!("{pasta}/salvar-como");
    let _ = std::fs::remove_dir_all(&destino);
    std::fs::create_dir_all(&destino).expect("criar a pasta do Salvar como");
    let config = CapturaConfig {
        pasta: destino.clone(),
        fechar_ao_copiar: false,
        ..CapturaConfig::default()
    };
    let sessao = nova_sessao_com(app, *escala, config);
    sessao.mostrar();
    bombear(400);
    let ctrl = gdk::ModifierType::CONTROL_MASK;
    let ctrl_shift = ctrl | gdk::ModifierType::SHIFT_MASK;
    assert!(
        sessao.tecla(0, gdk::Key::a, ctrl),
        "Ctrl+A seleciona a tela toda"
    );
    let gravados = || -> Vec<std::path::PathBuf> {
        std::fs::read_dir(&destino)
            .expect("ler a pasta do Salvar como")
            .map(|e| e.expect("entrada").path())
            .collect()
    };
    let confere_png = |caminho: &std::path::Path| {
        let nome = caminho.file_name().expect("nome").to_string_lossy();
        assert!(
            nome.starts_with("Clippit ") && nome.ends_with(".png"),
            "o nome proposto: {nome}"
        );
        let cabecalho = std::fs::read(caminho).expect("ler o PNG");
        assert_eq!(&cabecalho[..8], b"\x89PNG\r\n\x1a\n", "{nome} é um PNG");
        let largura = u32::from_be_bytes(cabecalho[16..20].try_into().expect("largura"));
        let altura = u32::from_be_bytes(cabecalho[20..24].try_into().expect("altura"));
        assert_eq!(
            (largura, altura),
            ((LARGURA * escala) as u32, (ALTURA * escala) as u32),
            "{nome} tem o tamanho da tela de exemplo, em pixels reais"
        );
    };

    // Cancelar.
    assert!(sessao.tecla(0, gdk::Key::S, ctrl_shift));
    let seletor = esperar_seletor();
    let arquivo = format!("{pasta}/{}.png", ambiente.rotulo("07-salvar-como"));
    let mut gravou = false;
    for _ in 0..10 {
        bombear(300);
        gravou = salvar(&seletor, &arquivo);
        if gravou {
            break;
        }
    }
    assert!(gravou, "o seletor de arquivos não desenhou");
    seletor.response(gtk::ResponseType::Cancel);
    bombear(500);
    assert!(seletor_de_arquivos().is_none(), "Cancelar fechou o seletor");
    assert!(sessao.ativa(), "cancelar não fecha a captura");
    assert!(gravados().is_empty(), "cancelar não grava nada");

    // Salvar.
    assert!(sessao.tecla(0, gdk::Key::S, ctrl_shift));
    let seletor = esperar_seletor();
    seletor.response(gtk::ResponseType::Accept);
    bombear(800);
    assert!(seletor_de_arquivos().is_none(), "Salvar fechou o seletor");
    let arquivos = gravados();
    assert_eq!(arquivos.len(), 1, "um PNG gravado: {arquivos:?}");
    confere_png(&arquivos[0]);

    // Ctrl+S salva direto: sem seletor, um segundo arquivo na mesma pasta.
    assert!(sessao.tecla(0, gdk::Key::s, ctrl));
    bombear(500);
    assert!(seletor_de_arquivos().is_none(), "Ctrl+S não abre seletor");
    let arquivos = gravados();
    assert_eq!(arquivos.len(), 2, "o Ctrl+S gravou outro PNG: {arquivos:?}");
    for arquivo in &arquivos {
        confere_png(arquivo);
    }
    assert!(
        sessao.ativa(),
        "com fechar_ao_copiar desligado a captura segue aberta"
    );
    sessao.fechar();
}

fn fluxo_do_editor(ambiente: &Ambiente) {
    let Ambiente {
        app, pasta, escala, ..
    } = ambiente;
    let (pasta, escala) = (pasta.as_str(), *escala);
    let rotulo = |nome: &str| ambiente.rotulo(nome);

    let sessao = nova_sessao(app, escala);
    sessao.mostrar();
    bombear(400);
    tirar_foto(&sessao, pasta, &rotulo("01-inicio"));

    // Arrasta uma área que pega a tabela e o gráfico: a seleção aparece, com as duas barras.
    let area = Retangulo::novo(30.0, 100.0, 900.0, 420.0);
    arrastar(
        &sessao,
        p(area.x, area.y),
        &[p(300.0, 250.0)],
        p(area.direita(), area.baixo()),
        false,
    );
    {
        let e = sessao.estado.borrow();
        let sel = e.selecao.retangulo().expect("seleção");
        assert!((sel.largura - area.largura).abs() < 1.0 && (sel.altura - area.altura).abs() < 1.0);
    }
    tirar_foto(&sessao, pasta, &rotulo("02-selecao"));

    // Sem ferramenta de desenho, arrastar dentro da seleção move a área e não anota nada.
    arrastar(
        &sessao,
        p(400.0, 300.0),
        &[p(405.0, 303.0)],
        p(410.0, 296.0),
        false,
    );
    assert!(anotacoes(&sessao).is_empty());
    {
        let e = sessao.estado.borrow();
        let sel = e.selecao.retangulo().expect("seleção");
        assert!(
            (sel.x - 40.0).abs() < 1e-6 && (sel.y - 96.0).abs() < 1e-6,
            "a área andou +10,-4: {sel:?}"
        );
    }
    arrastar(&sessao, p(410.0, 296.0), &[], p(400.0, 300.0), false);

    // Retângulo em volta da tabela (R).
    assert!(sessao.tecla(0, gdk::Key::r, gdk::ModifierType::empty()));
    assert_eq!(
        sessao.estado.borrow().prancheta.ferramenta(),
        Ferramenta::Retangulo
    );
    arrastar(
        &sessao,
        p(62.0, 150.0),
        &[p(300.0, 300.0)],
        p(610.0, 390.0),
        false,
    );
    assert_eq!(anotacoes(&sessao).len(), 1, "o retângulo entrou");
    assert!(matches!(anotacoes(&sessao)[0], Anotacao::Retangulo { .. }));
    // O recorte já sai com o contorno vermelho (borda esquerda do retângulo: x de 62 a 66).
    let sel = sessao.estado.borrow().selecao.retangulo().expect("seleção");
    let (r, g, b, _) = pixel_do_recorte(
        &sessao,
        ((63.0 - sel.x) * escala) as usize,
        ((250.0 - sel.y) * escala) as usize,
    );
    assert!(
        r > 200 && g < 90 && b < 90,
        "contorno vermelho no recorte: {r},{g},{b}"
    );

    // Marca-texto sobre o valor da terceira linha (H): sem escolher cor, sai amarelo.
    let centro = |i: f64| PRIMEIRA_LINHA + ALTURA_DA_LINHA * i + 10.0;
    sessao.tecla(0, gdk::Key::h, gdk::ModifierType::empty());
    arrastar(
        &sessao,
        p(478.0, centro(2.0)),
        &[p(540.0, centro(2.0))],
        p(585.0, centro(2.0)),
        false,
    );
    let Some(Anotacao::Marcador { cor, .. }) = anotacoes(&sessao).last().cloned() else {
        panic!("faltou o marca-texto");
    };
    assert_eq!(
        cor,
        Cor::rgb(0xff, 0xd6, 0x0a),
        "marca-texto começa amarelo"
    );

    // Mosaico sobre dois e-mails (M).
    sessao.tecla(0, gdk::Key::m, gdk::ModifierType::empty());
    arrastar(
        &sessao,
        p(246.0, centro(1.0) - 14.0),
        &[p(300.0, 270.0)],
        p(446.0, centro(2.0) + 14.0),
        false,
    );
    assert!(matches!(
        anotacoes(&sessao).last(),
        Some(Anotacao::Mosaico { .. })
    ));

    // Linha sob o título (L) e seta com Shift (A): sai em múltiplos de 45 graus.
    sessao.tecla(0, gdk::Key::l, gdk::ModifierType::empty());
    arrastar(
        &sessao,
        p(70.0, 134.0),
        &[p(250.0, 134.0)],
        p(420.0, 134.0),
        false,
    );
    sessao.tecla(0, gdk::Key::a, gdk::ModifierType::empty());
    arrastar(
        &sessao,
        p(790.0, 170.0),
        &[p(740.0, 220.0)],
        p(712.0, 246.0),
        true,
    );
    let Some(Anotacao::Seta { de, para, .. }) = anotacoes(&sessao).last().cloned() else {
        panic!("faltou a seta");
    };
    let (dx, dy) = ((para.x - de.x).abs(), (para.y - de.y).abs());
    assert!(
        dy < 1e-6 || dx < 1e-6 || (dx - dy).abs() < 1e-6,
        "a seta com Shift sai em múltiplos de 45°: {de:?} → {para:?}"
    );

    // Passos numerados (N): 1, 2, 3.
    sessao.tecla(0, gdk::Key::n, gdk::ModifierType::empty());
    for (i, linha) in [0.0, 1.0, 2.0].iter().enumerate() {
        let ponto = p(46.0, centro(*linha));
        arrastar(&sessao, ponto, &[], ponto, false);
        let Some(Anotacao::Passo { numero, .. }) = anotacoes(&sessao).last().cloned() else {
            panic!("faltou o passo {}", i + 1);
        };
        assert_eq!(numero, i as u32 + 1);
    }

    // Texto (T): clica, digita e confirma.
    sessao.tecla(0, gdk::Key::t, gdk::ModifierType::empty());
    arrastar(&sessao, p(640.0, 105.0), &[], p(640.0, 105.0), false);
    assert!(sessao.texto_aberto(), "o clique abriu a caixa de texto");
    sessao.janelas.borrow()[0]
        .texto
        .vista
        .buffer()
        .set_text("Conferir este valor\nantes de enviar");
    tirar_foto(&sessao, pasta, &rotulo("03-texto-aberto"));
    sessao.confirmar_texto();
    assert!(!sessao.texto_aberto());
    assert!(matches!(
        anotacoes(&sessao).last(),
        Some(Anotacao::Texto { .. })
    ));

    // Lápis sublinhando o último valor (P) e elipse em volta de outro (E).
    sessao.tecla(0, gdk::Key::p, gdk::ModifierType::empty());
    let onda: Vec<Ponto> = (0..20)
        .map(|i| {
            p(
                480.0 + f64::from(i) * 5.0,
                centro(4.0) + 14.0 + 3.0 * (f64::from(i) * 1.2).sin(),
            )
        })
        .collect();
    arrastar(
        &sessao,
        p(480.0, centro(4.0) + 14.0),
        &onda,
        p(580.0, centro(4.0) + 14.0),
        false,
    );
    sessao.tecla(0, gdk::Key::e, gdk::ModifierType::empty());
    arrastar(
        &sessao,
        p(470.0, centro(3.0) - 16.0),
        &[p(520.0, centro(3.0))],
        p(600.0, centro(3.0) + 16.0),
        false,
    );
    tirar_foto(&sessao, pasta, &rotulo("04-anotado"));

    // O que iria para a área de transferência, a tela de origem e as anotações em JSON: o QA do binário de
    // verdade (`--imagem`, `--anotacoes` e `--saida`) confere se sai o mesmo recorte.
    let recorte = sessao.recorte().expect("recorte").expect("seleção");
    let mut arquivo = std::fs::File::create(format!("{pasta}/{}.png", rotulo("06-recorte")))
        .expect("arquivo do recorte");
    recorte
        .write_to_png(&mut arquivo)
        .expect("gravar o recorte");
    let mut arquivo =
        std::fs::File::create(format!("{pasta}/tela-de-exemplo.png")).expect("arquivo da tela");
    tela_de_exemplo(escala)
        .write_to_png(&mut arquivo)
        .expect("gravar a tela");
    std::fs::write(
        format!("{pasta}/anotacoes.json"),
        serde_json::to_string_pretty(&anotacoes(&sessao)).expect("JSON"),
    )
    .expect("gravar as anotações");
    let area = sessao.estado.borrow().selecao.retangulo().expect("seleção");
    std::fs::write(
        format!("{pasta}/selecao.txt"),
        format!("{},{},{},{}", area.x, area.y, area.largura, area.altura),
    )
    .expect("gravar a seleção");

    let total = anotacoes(&sessao).len();
    assert_eq!(total, 11, "esperava as 11 anotações, vieram {total}");

    // Desfazer e refazer pelo teclado e pelos botões.
    let ctrl = gdk::ModifierType::CONTROL_MASK;
    sessao.tecla(0, gdk::Key::z, ctrl);
    assert_eq!(anotacoes(&sessao).len(), total - 1);
    sessao.tecla(0, gdk::Key::Z, ctrl | gdk::ModifierType::SHIFT_MASK);
    assert_eq!(anotacoes(&sessao).len(), total);
    sessao.tecla(0, gdk::Key::z, ctrl);
    sessao.tecla(0, gdk::Key::y, ctrl);
    assert_eq!(anotacoes(&sessao).len(), total);

    // O seletor de cor aberto (é uma janela à parte, então a foto é só dele).
    {
        let barra = sessao.janelas.borrow()[0].ferramentas.raiz.clone();
        let menu = achar::<gtk::MenuButton>(barra.upcast_ref()).expect("botão de cor");
        menu.popup();
        bombear(500);
        if let Some(popover) = menu.popover() {
            let arquivo = format!("{pasta}/{}.png", rotulo("05-seletor-de-cor"));
            let mut gravou = salvar(&popover, &arquivo);
            if !gravou {
                bombear(500);
                gravou = salvar(&popover, &arquivo);
            }
            assert!(gravou, "o seletor de cor não desenhou");
        }
        menu.popdown();
        bombear(100);
    }

    // Esc fecha só o que está aberto; sem nada aberto, fecha a captura.
    sessao.tecla(0, gdk::Key::t, gdk::ModifierType::empty());
    arrastar(&sessao, p(100.0, 360.0), &[], p(100.0, 360.0), false);
    assert!(sessao.texto_aberto());
    sessao.tecla(0, gdk::Key::Escape, gdk::ModifierType::empty());
    assert!(!sessao.texto_aberto(), "Esc descartou o texto");
    assert!(sessao.ativa(), "mas a captura continua aberta");
    assert_eq!(anotacoes(&sessao).len(), total);
    sessao.tecla(0, gdk::Key::Escape, gdk::ModifierType::empty());
    assert!(!sessao.ativa(), "o segundo Esc fecha a captura");
}

fn barras_e_cursores(ambiente: &Ambiente) {
    let sessao = nova_sessao(&ambiente.app, ambiente.escala);
    sessao.mostrar();
    bombear(300);
    sessao.pre_selecionar(Retangulo::novo(100.0, 100.0, 400.0, 300.0), None);
    bombear(300);
    {
        let janelas = sessao.janelas.borrow();
        let barra: &BarraFerramentas = &janelas[0].ferramentas;
        assert!(
            barra.raiz.is_visible(),
            "a barra de ferramentas aparece com a seleção"
        );
        assert_eq!(barra.ferramentas.len(), Ferramenta::TODAS.len());
        let ativas: Vec<_> = barra
            .ferramentas
            .iter()
            .filter(|(_, b)| b.is_active())
            .map(|(f, _)| *f)
            .collect();
        assert_eq!(
            ativas,
            vec![Ferramenta::Selecionar],
            "só uma ferramenta marcada"
        );
        assert!(!barra.desfazer.is_sensitive(), "nada para desfazer ainda");
        assert!(
            !barra.preenchido.is_sensitive(),
            "preenchido só vale para retângulo e elipse"
        );
    }
    // A tecla escolhe a ferramenta e a barra acompanha.
    sessao.tecla(0, gdk::Key::r, gdk::ModifierType::empty());
    {
        let janelas = sessao.janelas.borrow();
        let barra = &janelas[0].ferramentas;
        let ativa = barra
            .ferramentas
            .iter()
            .find(|(_, b)| b.is_active())
            .map(|(f, _)| *f);
        assert_eq!(ativa, Some(Ferramenta::Retangulo));
        assert!(barra.preenchido.is_sensitive());
    }
    // Clicar no botão da ferramenta também vale (o botão avisa a sessão, que não volta a avisar o botão).
    let seta = sessao.janelas.borrow()[0]
        .ferramentas
        .ferramentas
        .iter()
        .find(|(f, _)| *f == Ferramenta::Seta)
        .map(|(_, b)| b.clone())
        .expect("botão da seta");
    seta.set_active(true);
    assert_eq!(
        sessao.estado.borrow().prancheta.ferramenta(),
        Ferramenta::Seta
    );
    // O cursor combina com a ferramenta.
    {
        let e = sessao.estado.borrow();
        let ferramenta = e.prancheta.ferramenta();
        assert_eq!(
            cursor_do_ponteiro(&e.selecao, ferramenta, false, p(300.0, 250.0)),
            "crosshair"
        );
    }
    // Escolher cor pelo botão da paleta: a cor da barra e a do estilo ficam iguais.
    let azul = Cor::rgb(0x4c, 0x9d, 0xff);
    let botao_azul = sessao.janelas.borrow()[0]
        .ferramentas
        .cores
        .iter()
        .find(|(c, _, _)| *c == azul)
        .map(|(_, b, _)| b.clone())
        .expect("botão azul");
    botao_azul.emit_clicked();
    assert_eq!(sessao.estado.borrow().prancheta.estilo().cor, azul);
    assert!(botao_azul.has_css_class("marcada"));
    // Espessura pelo teclado e pela roda: sobe e desce dentro dos limites.
    for _ in 0..40 {
        sessao.tecla(0, gdk::Key::plus, gdk::ModifierType::SHIFT_MASK);
    }
    assert_eq!(sessao.estado.borrow().prancheta.estilo().espessura, 24.0);
    for _ in 0..40 {
        sessao.tecla(0, gdk::Key::minus, gdk::ModifierType::empty());
    }
    assert_eq!(sessao.estado.borrow().prancheta.estilo().espessura, 1.0);
    assert!(sessao.ativa());
    sessao.fechar();
}
