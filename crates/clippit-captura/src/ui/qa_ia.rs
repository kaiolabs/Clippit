//! QA da parte de IA da captura num display de verdade (ver `qa_visual.rs`): ler o texto, esconder dados
//! sensíveis, perguntar, traduzir, o aviso de nuvem e as respostas que chegam tarde, conversando com um
//! `clippit-correct` de mentira: um roteiro `sh` que devolve o que o teste deixou em arquivos e anota cada
//! chamada. Roda dentro do mesmo teste `qa_captura`, porque o GTK só inicia uma vez por processo.
//!
//! O que se confere aqui, além das imagens PNG de cada tela: que o OCR e a pergunta recebem a imagem já
//! achatada (com as anotações), que o arquivo temporário some, que nada vai para a nuvem sem um clique, que
//! as tarjas caem em cima do que foi lido (mesmo se a seleção andar durante o OCR) e saem em preto no recorte,
//! e que uma resposta atrasada de um painel já fechado não aparece no seguinte.

use super::painel_ia::{Atalho, PainelIa, Vista};
use super::qa_visual::{
    anotacoes, arrastar, bombear, medir, nova_sessao_com, p, pixel_do_recorte, tirar_foto,
    Ambiente, ALTURA, ALTURA_DA_LINHA, COLUNAS, LARGURA, LINHAS, LINHA_DO_CPF, PRIMEIRA_LINHA,
};
use super::sessao::Sessao;
use crate::anotacao::Anotacao;
use crate::captura::imagem::pixel;
use crate::geometria::Retangulo;
use crate::ia::{ClippitCorrect, ErroIa};
use crate::saida::{self, Copia};
use clippit_core::config::CapturaConfig;
use gtk::glib::translate::IntoGlib;
use gtk::prelude::*;
use gtk::{gdk, glib};
use rust_i18n::t;
use serde_json::json;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// O `clippit-correct` de mentira. `$1` é a flag do pedido; o que ele devolve vem dos arquivos ao lado do
/// roteiro, e cada chamada fica anotada em `chamadas.log`. A imagem recebida é copiada na hora, porque o app
/// apaga o arquivo temporário assim que o pedido termina.
const ROTEIRO: &str = r#"
PASTA=$(dirname "$0")
echo "$1" >> "$PASTA/chamadas.log"
espera() { [ -f "$PASTA/atraso" ] && sleep "$(cat "$PASTA/atraso")"; return 0; }
case "$1" in
  --ocr-texto)
    echo "$2" > "$PASTA/ultimo-caminho.txt"; cp "$2" "$PASTA/recebida.png"
    espera; cat "$PASTA/ocr-texto.txt" ;;
  --ocr-caixas)
    echo "$2" > "$PASTA/ultimo-caminho.txt"; cp "$2" "$PASTA/recebida.png"
    espera; cat "$PASTA/ocr-caixas.json" ;;
  --ver-imagem-destino)
    n=$(grep -c -- '--ver-imagem-destino' "$PASTA/chamadas.log")
    [ -f "$PASTA/atraso-destino-$n" ] && sleep "$(cat "$PASTA/atraso-destino-$n")"
    if [ -f "$PASTA/destino-$n.json" ]; then cat "$PASTA/destino-$n.json"; else cat "$PASTA/destino.json"; fi ;;
  --ver-imagem)
    echo "$2" > "$PASTA/ultimo-caminho.txt"; cp "$2" "$PASTA/recebida.png"
    cat > "$PASTA/ultima-pergunta.json"
    espera; cat "$PASTA/resposta.json" ;;
  *)
    echo "flag desconhecida: $1" >&2; exit 2 ;;
esac
"#;

const LOCAL: &str = r#"{"pode_enviar": true, "aviso": "", "local": true, "nuvem": false,
    "provedor": "IA local", "modelo": "/home/qa/modelos/Qwen3.5-4B-Q4_K_M.gguf",
    "visao": true, "ocr": true}"#;
const MODELO_LOCAL: &str = "Qwen3.5-4B-Q4_K_M";
const NUVEM: &str = r#"{"pode_enviar": true, "aviso": "", "local": false, "nuvem": true,
    "provedor": "OpenAI", "modelo": "gpt-5.1", "visao": true, "ocr": false}"#;
const NUVEM_DESLIGADA: &str = r#"{"pode_enviar": false,
    "aviso": "A nuvem está desligada. Ligue em Configurações → Provedores de IA.",
    "local": false, "nuvem": true, "provedor": "OpenAI", "modelo": "padrao",
    "visao": true, "ocr": true}"#;

/// Uma resposta com negrito, lista e código: o painel mostra formatada, "Copiar" leva o texto como veio.
const RESPOSTA: &str = "**Resumo**: a tabela lista 5 clientes com pedidos em aberto.\n\n- Maria Souza: R$ 1.250,00\n- João Pereira: R$ 480,90\n\nTotal: `R$ 5.097,40`";

const PRETO: (u8, u8, u8, u8) = (0, 0, 0, 255);

/// Uma seleção pequena no canto: sobra lugar ao lado dela para o painel (numa tela de 960 de largura, uma
/// seleção grande não deixa; aí o painel entra dentro dela, e isso também é conferido).
const AREA_DO_PAINEL: Retangulo = Retangulo {
    x: 40.0,
    y: 80.0,
    largura: 360.0,
    altura: 240.0,
};

/// O `clippit-correct` de mentira e a pasta onde ele conversa com o teste.
struct Falso {
    pasta: PathBuf,
}

impl Falso {
    fn novo(raiz: &str) -> Self {
        let pasta = PathBuf::from(raiz).join("ia");
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).expect("pasta do clippit-correct falso");
        std::fs::write(pasta.join("correct.sh"), ROTEIRO).expect("roteiro do falso");
        Self { pasta }
    }

    /// O programa para a sessão usar no lugar do `clippit-correct`.
    fn correct(&self) -> ClippitCorrect {
        ClippitCorrect::com_programa(
            PathBuf::from("/bin/sh"),
            vec![self.pasta.join("correct.sh").into_os_string()],
        )
    }

    fn definir(&self, nome: &str, conteudo: &str) {
        std::fs::write(self.pasta.join(nome), conteudo)
            .unwrap_or_else(|e| panic!("gravar {nome}: {e}"));
    }

    fn ler(&self, nome: &str) -> String {
        std::fs::read_to_string(self.pasta.join(nome)).unwrap_or_default()
    }

    fn chamadas(&self) -> Vec<String> {
        self.ler("chamadas.log").lines().map(String::from).collect()
    }

    /// Esquece as chamadas, as esperas e os destinos por chamada de antes.
    fn zerar(&self) {
        let _ = std::fs::remove_file(self.pasta.join("chamadas.log"));
        let _ = std::fs::remove_file(self.pasta.join("atraso"));
        for entrada in std::fs::read_dir(&self.pasta)
            .into_iter()
            .flatten()
            .flatten()
        {
            let nome = entrada.file_name().to_string_lossy().into_owned();
            if nome.starts_with("destino-") || nome.starts_with("atraso-destino-") {
                let _ = std::fs::remove_file(entrada.path());
            }
        }
    }

    fn resposta(&self, texto: &str, modo: &str, destino: &str) {
        let destino: serde_json::Value = serde_json::from_str(destino).expect("destino do QA");
        self.definir(
            "resposta.json",
            &json!({ "resposta": texto, "modo": modo, "destino": destino }).to_string(),
        );
    }
}

// ---- utilitários -------------------------------------------------------------------------------

/// Espera (bombeando o laço da tela) até `pronto` dar certo ou o tempo acabar.
fn esperar(ms: u64, mut pronto: impl FnMut() -> bool) -> bool {
    let fim = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < fim {
        if pronto() {
            return true;
        }
        bombear(20);
    }
    pronto()
}

/// Espera o primeiro desenho da janela: antes dele nenhum widget tem tamanho.
fn esperar_desenho(sessao: &Sessao) {
    assert!(
        esperar(10_000, || {
            let j = sessao.janelas.borrow();
            j[0].painel.raiz.width() > 0 && j[0].barra.raiz.width() > 0
        }),
        "a janela não chegou a ser desenhada"
    );
}

/// O texto que está na área de transferência agora.
fn texto_copiado() -> Option<String> {
    let clipboard = gdk::Display::default()?.clipboard();
    let achado: Rc<RefCell<Option<Option<String>>>> = Rc::default();
    glib::spawn_future_local({
        let achado = achado.clone();
        async move {
            let texto = clipboard
                .read_text_future()
                .await
                .ok()
                .flatten()
                .map(|t| t.to_string());
            *achado.borrow_mut() = Some(texto);
        }
    });
    esperar(3000, || achado.borrow().is_some());
    let resultado = achado.borrow_mut().take();
    resultado.flatten()
}

fn ler_png(caminho: &Path) -> cairo::ImageSurface {
    let mut arquivo =
        std::fs::File::open(caminho).unwrap_or_else(|e| panic!("abrir {}: {e}", caminho.display()));
    cairo::ImageSurface::create_from_png(&mut arquivo)
        .unwrap_or_else(|e| panic!("ler {}: {e}", caminho.display()))
}

/// Onde o widget está na janela (pixels lógicos).
fn caixa_de(widget: &impl IsA<gtk::Widget>, referencia: &impl IsA<gtk::Widget>) -> Retangulo {
    let r = widget
        .compute_bounds(referencia)
        .expect("o widget não está na janela");
    Retangulo::novo(
        f64::from(r.x()),
        f64::from(r.y()),
        f64::from(r.width()),
        f64::from(r.height()),
    )
}

fn dentro(a: &Retangulo, b: &Retangulo) -> bool {
    a.x >= b.x - 0.5
        && a.y >= b.y - 0.5
        && a.direita() <= b.direita() + 0.5
        && a.baixo() <= b.baixo() + 0.5
}

/// Aperta o Esc no campo de perguntas, pelo controlador que o painel pôs nele (a fase de captura).
fn esc_no_campo(campo: &gtk::Entry) -> bool {
    let controladores = campo.observe_controllers();
    for i in 0..controladores.n_items() {
        let Some(c) = controladores
            .item(i)
            .and_then(|o| o.downcast::<gtk::EventControllerKey>().ok())
        else {
            continue;
        };
        if c.propagation_phase() != gtk::PropagationPhase::Capture {
            continue;
        }
        let tratou = c.emit_by_name::<bool>(
            "key-pressed",
            &[
                &gdk::Key::Escape.into_glib(),
                &0_u32,
                &gdk::ModifierType::empty(),
            ],
        );
        if tratou {
            return true;
        }
    }
    false
}

fn config_sem_fechar() -> CapturaConfig {
    CapturaConfig {
        fechar_ao_copiar: false,
        ..CapturaConfig::default()
    }
}

/// Uma sessão nova falando com o `clippit-correct` de mentira.
fn abrir(ambiente: &Ambiente, falso: &Falso, config: CapturaConfig) -> Rc<Sessao> {
    let sessao = nova_sessao_com(&ambiente.app, ambiente.escala, config);
    sessao.usar_correct(falso.correct());
    sessao.mostrar();
    bombear(300);
    sessao
}

/// O que o painel mostra agora.
fn vista_de(sessao: &Sessao) -> Vista {
    sessao.janelas.borrow()[0].painel.vista()
}

/// Os controles do painel, copiados para fora do `RefCell` da sessão: os cliques e o Enter chamam a sessão de
/// volta, que também lê a lista de janelas.
struct Controles {
    campo: gtk::Entry,
    enviar: gtk::Button,
    copiar: gtk::Button,
}

fn controles(sessao: &Sessao) -> Controles {
    let j = sessao.janelas.borrow();
    let painel: &PainelIa = &j[0].painel;
    Controles {
        campo: painel.campo.clone(),
        enviar: painel.enviar.clone(),
        copiar: painel.copiar.clone(),
    }
}

fn atalho(sessao: &Sessao, qual: Atalho) -> gtk::Button {
    let j = sessao.janelas.borrow();
    j[0].painel
        .atalhos
        .iter()
        .find(|(a, _)| *a == qual)
        .map(|(_, b)| b.clone())
        .expect("botão do atalho")
}

fn texto_do_aviso(sessao: &Sessao) -> String {
    sessao.janelas.borrow()[0].toast.label().to_string()
}

fn botoes_de_ia(sessao: &Sessao) -> [gtk::Button; 4] {
    let j = sessao.janelas.borrow();
    [
        j[0].barra.ler_texto.clone(),
        j[0].barra.esconder.clone(),
        j[0].barra.perguntar.clone(),
        j[0].barra.traduzir.clone(),
    ]
}

fn painel_visivel(sessao: &Sessao) -> bool {
    sessao.janelas.borrow()[0].painel.raiz.is_visible()
}

// ---- a tela de exemplo vista pelo OCR de mentira ---------------------------------------------

/// As palavras de um texto escrito na tela de exemplo a partir de `x`, `y` (lógico): (palavra, x, y,
/// largura, altura), medidas com a mesma fonte com que a tela foi desenhada.
fn palavras_de(texto: &str, x: f64, y: f64, tamanho: f64) -> Vec<(String, f64, f64, f64, f64)> {
    let mut saida = Vec::new();
    let mut inicio = 0;
    for palavra in texto.split(' ') {
        let (antes, _) = medir(&texto[..inicio], tamanho);
        let (largura, altura) = medir(palavra, tamanho);
        saida.push((palavra.to_string(), x + antes, y, largura, altura));
        inicio += palavra.len() + 1;
    }
    saida
}

fn linha_do_ocr(
    area: &Retangulo,
    escala: f64,
    palavras: &[(String, f64, f64, f64, f64)],
) -> serde_json::Value {
    let x0 = palavras.iter().map(|w| w.1).fold(f64::MAX, f64::min);
    let y0 = palavras.iter().map(|w| w.2).fold(f64::MAX, f64::min);
    let x1 = palavras.iter().map(|w| w.1 + w.3).fold(f64::MIN, f64::max);
    let y1 = palavras.iter().map(|w| w.2 + w.4).fold(f64::MIN, f64::max);
    json!({
        "texto": palavras.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" "),
        "x": (x0 - area.x) * escala, "y": (y0 - area.y) * escala,
        "largura": (x1 - x0) * escala, "altura": (y1 - y0) * escala,
        "palavras": palavras.iter().map(|(t, x, y, l, h)| json!({
            "texto": t,
            "x": (x - area.x) * escala, "y": (y - area.y) * escala,
            "largura": l * escala, "altura": h * escala,
            "confianca": 95.0,
        })).collect::<Vec<_>>(),
    })
}

/// O que o OCR de mentira acha dentro de `area` (lógico): uma linha por linha da tabela e a do CPF. Sem
/// `sensivel`, ficam de fora os e-mails e o CPF.
fn caixas_do_ocr(area: &Retangulo, escala: f64, sensivel: bool) -> String {
    let mut linhas = Vec::new();
    for (i, (nome, email, valor)) in LINHAS.iter().enumerate() {
        let y = PRIMEIRA_LINHA + ALTURA_DA_LINHA * i as f64;
        let mut palavras = palavras_de(nome, COLUNAS[0], y, 16.0);
        if sensivel {
            palavras.extend(palavras_de(email, COLUNAS[1], y, 16.0));
        }
        palavras.extend(palavras_de(valor, COLUNAS[2], y, 16.0));
        linhas.push(linha_do_ocr(area, escala, &palavras));
    }
    if sensivel {
        let (texto, x, y) = LINHA_DO_CPF;
        linhas.push(linha_do_ocr(area, escala, &palavras_de(texto, x, y, 14.0)));
    }
    json!({
        "largura": area.largura * escala,
        "altura": area.altura * escala,
        "linhas": linhas,
    })
    .to_string()
}

/// A caixa (x, y, largura, altura; lógico) de um texto escrito na tela de exemplo.
type Caixa = (f64, f64, f64, f64);

fn caixa_de_texto(texto: &str, x: f64, y: f64, tamanho: f64) -> Caixa {
    let (l, a) = medir(texto, tamanho);
    (x, y, l, a)
}

/// O ponto do meio de uma caixa.
fn meio(c: Caixa) -> (f64, f64) {
    (c.0 + c.2 / 2.0, c.1 + c.3 / 2.0)
}

/// Os quatro cantos (dois pixels para dentro) e o meio de uma caixa estão em preto no recorte atual? Uma tarja
/// que saiu do lugar, mesmo por pouco, deixa um canto de fora.
fn confere_tapada(sessao: &Sessao, escala: f64, c: Caixa, o_que: &str) {
    let pontos = [
        ("canto de cima à esquerda", (c.0 + 2.0, c.1 + 2.0)),
        ("canto de cima à direita", (c.0 + c.2 - 2.0, c.1 + 2.0)),
        ("canto de baixo à esquerda", (c.0 + 2.0, c.1 + c.3 - 2.0)),
        (
            "canto de baixo à direita",
            (c.0 + c.2 - 2.0, c.1 + c.3 - 2.0),
        ),
        ("meio", meio(c)),
    ];
    for (nome, ponto) in pontos {
        assert_eq!(
            pixel_em(sessao, escala, ponto),
            PRETO,
            "{o_que}: o {nome} ficou sem a tarja"
        );
    }
}

/// O pixel do recorte atual que cai em cima de um ponto da tela (lógico).
fn pixel_em(sessao: &Sessao, escala: f64, ponto: (f64, f64)) -> (u8, u8, u8, u8) {
    let sel = sessao.estado.borrow().selecao.retangulo().expect("seleção");
    pixel_do_recorte(
        sessao,
        ((ponto.0 - sel.x) * escala) as usize,
        ((ponto.1 - sel.y) * escala) as usize,
    )
}

// ---- os fluxos ------------------------------------------------------------------------------

pub(super) fn fluxos_da_ia(ambiente: &Ambiente) {
    assert_eq!(
        saida::copia_do_ambiente(),
        Copia::Gtk,
        "rode o QA sem WAYLAND_DISPLAY (a cópia tem de ir pelo GTK, que é o que o Broadway tem)"
    );
    let falso = Falso::novo(&ambiente.pasta);
    barra_com_e_sem_ia(ambiente, &falso);
    ler_texto(ambiente, &falso);
    esconder_dados(ambiente, &falso);
    painel_local(ambiente, &falso);
    painel_na_nuvem(ambiente, &falso);
    traduzir_local(ambiente, &falso);
    resposta_atrasada(ambiente, &falso);
    destino_atrasado(ambiente, &falso);
    sem_clippit_correct(ambiente, &falso);
    destino_bloqueado(ambiente, &falso);
}

/// As quatro ações aparecem por padrão e somem com `ia_acoes = false`.
fn barra_com_e_sem_ia(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: barra com e sem IA");
    let pasta = ambiente.pasta.as_str();
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    for botao in botoes_de_ia(&sessao) {
        assert!(botao.is_visible() && botao.is_sensitive());
    }
    tirar_foto(&sessao, pasta, &ambiente.rotulo("07-barra-com-ia"));
    sessao.fechar();
    bombear(100);

    let sessao = abrir(
        ambiente,
        falso,
        CapturaConfig {
            ia_acoes: false,
            ..config_sem_fechar()
        },
    );
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    for botao in botoes_de_ia(&sessao) {
        assert!(
            !botao.is_visible(),
            "com ia_acoes desligado a barra não tem IA"
        );
    }
    {
        let j = sessao.janelas.borrow();
        assert!(j[0].barra.copiar.is_visible(), "o resto da barra continua");
    }
    tirar_foto(&sessao, pasta, &ambiente.rotulo("08-barra-sem-ia"));
    sessao.fechar();
    bombear(100);
}

/// Ler texto: o OCR recebe a imagem achatada, as ações travam enquanto roda, o texto vai para a área de
/// transferência, o arquivo temporário some e (com "fechar ao copiar") a captura fecha sozinha.
fn ler_texto(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: ler texto");
    let escala = ambiente.escala;
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    let area = Retangulo::novo(40.0, 150.0, 560.0, 260.0);
    sessao.pre_selecionar(area, None);
    bombear(300);
    // Um contorno vermelho: o que o OCR recebe é a imagem com ele, não a tela crua.
    sessao.tecla(0, gdk::Key::r, gdk::ModifierType::empty());
    arrastar(
        &sessao,
        p(60.0, 170.0),
        &[p(200.0, 250.0)],
        p(580.0, 380.0),
        false,
    );
    assert_eq!(anotacoes(&sessao).len(), 1);

    let texto = "Cliente  E-mail  Valor\nMaria Souza  maria.souza@exemplo.com  R$ 1.250,00";
    falso.zerar();
    falso.definir("ocr-texto.txt", &format!("\n  {texto}  \n\n"));
    falso.definir("atraso", "0.5");
    let [ler, ..] = botoes_de_ia(&sessao);
    ler.emit_clicked();
    assert!(sessao.ia_ocupada());
    bombear(150);
    for botao in botoes_de_ia(&sessao) {
        assert!(
            !botao.is_sensitive(),
            "enquanto a IA trabalha, as quatro ações ficam travadas"
        );
    }
    assert_eq!(texto_do_aviso(&sessao), t!("captura.ia_lendo"));
    // Chamar de novo no meio do trabalho não dispara outro OCR.
    sessao.ler_texto();
    assert!(
        esperar(10_000, || !sessao.ia_ocupada()),
        "o OCR de mentira terminou"
    );
    assert_eq!(falso.chamadas(), ["--ocr-texto"], "um OCR só");
    for botao in botoes_de_ia(&sessao) {
        assert!(botao.is_sensitive(), "terminou: as ações voltam");
    }
    assert_eq!(
        texto_copiado().as_deref(),
        Some(texto),
        "o texto aparado foi copiado"
    );
    assert_eq!(
        texto_do_aviso(&sessao),
        t!(
            "captura.ia_texto_copiado",
            caracteres = texto.chars().count()
        )
    );
    assert!(sessao.ativa(), "sem 'fechar ao copiar' a captura continua");

    // A imagem que o OCR recebeu é o recorte achatado, com o contorno.
    let recebida = ler_png(&falso.pasta.join("recebida.png"));
    let recorte = sessao.recorte().expect("recorte").expect("seleção");
    assert_eq!(
        (recebida.width(), recebida.height()),
        (recorte.width(), recorte.height())
    );
    let ponto = (
        ((61.0 - area.x) * escala) as usize,
        ((250.0 - area.y) * escala) as usize,
    );
    let (r, g, b, _) = pixel(&recebida, ponto.0, ponto.1);
    assert!(
        r > 200 && g < 90 && b < 90,
        "o contorno vermelho foi junto: {r},{g},{b}"
    );
    assert_eq!(
        pixel(&recebida, ponto.0, ponto.1),
        pixel(&recorte, ponto.0, ponto.1)
    );
    let caminho = falso.ler("ultimo-caminho.txt");
    assert!(
        !Path::new(caminho.trim()).exists(),
        "o arquivo temporário {caminho} deveria ter sumido"
    );

    // Sem texto na imagem: avisa e não copia nada novo.
    falso.definir("atraso", "0");
    falso.definir("ocr-texto.txt", "\n \n");
    ler.emit_clicked();
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    assert_eq!(texto_do_aviso(&sessao), t!("captura.ia_sem_texto"));
    assert_eq!(
        texto_copiado().as_deref(),
        Some(texto),
        "a cópia de antes continua"
    );
    sessao.fechar();
    bombear(100);

    // Com "fechar ao copiar" (o padrão) a captura fecha logo depois de copiar o texto.
    let sessao = abrir(ambiente, falso, CapturaConfig::default());
    sessao.pre_selecionar(area, None);
    bombear(300);
    falso.definir("ocr-texto.txt", "texto que fica copiado");
    let [ler, ..] = botoes_de_ia(&sessao);
    ler.emit_clicked();
    assert!(
        esperar(10_000, || !sessao.ativa()),
        "a captura fechou depois de copiar"
    );
    assert_eq!(texto_copiado().as_deref(), Some("texto que fica copiado"));
}

/// Esconder dados sensíveis: uma tarja por e-mail e uma pelo CPF, em preto no recorte, só neles, desfeitas de
/// uma vez com Ctrl+Z; e as tarjas ficam no lugar mesmo se a seleção andar enquanto o OCR roda.
fn esconder_dados(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: esconder dados sensíveis");
    let (pasta, escala) = (ambiente.pasta.as_str(), ambiente.escala);
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    let area = Retangulo::novo(40.0, 150.0, 560.0, 260.0);
    sessao.pre_selecionar(area, None);
    bombear(300);
    let ctrl = gdk::ModifierType::CONTROL_MASK;
    let [_, esconder, ..] = botoes_de_ia(&sessao);

    let email = |i: usize| {
        caixa_de_texto(
            LINHAS[i].1,
            COLUNAS[1],
            PRIMEIRA_LINHA + ALTURA_DA_LINHA * i as f64,
            16.0,
        )
    };
    let valor = |i: usize| {
        caixa_de_texto(
            LINHAS[i].2,
            COLUNAS[2],
            PRIMEIRA_LINHA + ALTURA_DA_LINHA * i as f64,
            16.0,
        )
    };
    let cpf = {
        let (texto, x, y) = LINHA_DO_CPF;
        let numero = texto.rsplit(' ').next().expect("número do CPF");
        let (antes, _) = medir(&texto[..texto.len() - numero.len()], 14.0);
        caixa_de_texto(numero, x + antes, y, 14.0)
    };
    let email_antes = pixel_em(&sessao, escala, meio(email(1)));
    let valor_antes = pixel_em(&sessao, escala, meio(valor(1)));
    let cpf_antes = pixel_em(&sessao, escala, meio(cpf));
    assert_ne!(email_antes, PRETO);
    assert_ne!(cpf_antes, PRETO);

    falso.zerar();
    falso.definir("ocr-caixas.json", &caixas_do_ocr(&area, escala, true));
    esconder.emit_clicked();
    assert!(sessao.ia_ocupada());
    assert_eq!(texto_do_aviso(&sessao), t!("captura.ia_escondendo"));
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    assert_eq!(falso.chamadas(), ["--ocr-caixas"]);
    let notas = anotacoes(&sessao);
    let [Anotacao::Tarjas { areas }] = notas.as_slice() else {
        panic!("esperava uma anotação de tarjas, veio {notas:?}");
    };
    assert_eq!(areas.len(), 6, "5 e-mails e o CPF: {areas:?}");
    assert_eq!(
        texto_do_aviso(&sessao),
        t!("captura.ia_escondeu_varios", n = 6)
    );
    for i in 0..LINHAS.len() {
        confere_tapada(&sessao, escala, email(i), &format!("e-mail da linha {i}"));
    }
    confere_tapada(&sessao, escala, cpf, "o número do CPF");
    assert_eq!(
        pixel_em(&sessao, escala, meio(valor(1))),
        valor_antes,
        "o valor ao lado do e-mail não foi tapado"
    );
    // A palavra "CPF" da mesma linha também fica de fora: só o número é dado.
    let (_, x_cpf, y_cpf) = LINHA_DO_CPF;
    let rotulo_cpf = meio(caixa_de_texto("CPF", x_cpf, y_cpf, 14.0));
    assert_ne!(
        pixel_em(&sessao, escala, rotulo_cpf),
        PRETO,
        "a palavra CPF não é dado"
    );
    tirar_foto(&sessao, pasta, &ambiente.rotulo("09-tarjas"));

    // Ctrl+Z desfaz todas as tarjas de uma vez; Ctrl+Y põe de volta.
    sessao.tecla(0, gdk::Key::z, ctrl);
    assert!(anotacoes(&sessao).is_empty());
    assert_eq!(pixel_em(&sessao, escala, meio(email(1))), email_antes);
    assert_eq!(pixel_em(&sessao, escala, meio(cpf)), cpf_antes);
    sessao.tecla(0, gdk::Key::y, ctrl);
    assert_eq!(anotacoes(&sessao).len(), 1);
    assert_eq!(pixel_em(&sessao, escala, meio(email(1))), PRETO);
    sessao.tecla(0, gdk::Key::z, ctrl);

    // A seleção anda enquanto o OCR roda: as tarjas continuam em cima do que foi lido.
    let valor2_antes = pixel_em(&sessao, escala, meio(valor(2)));
    falso.definir("atraso", "0.6");
    esconder.emit_clicked();
    bombear(100);
    assert!(sessao.ia_ocupada());
    arrastar(
        &sessao,
        p(300.0, 300.0),
        &[p(310.0, 300.0)],
        p(330.0, 310.0),
        false,
    );
    let nova = sessao.estado.borrow().selecao.retangulo().expect("seleção");
    assert!(
        (nova.x - 70.0).abs() < 1e-6 && (nova.y - 160.0).abs() < 1e-6,
        "a seleção andou +30,+10: {nova:?}"
    );
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    assert_eq!(anotacoes(&sessao).len(), 1);
    confere_tapada(
        &sessao,
        escala,
        email(2),
        "a tarja fica em cima do e-mail, não da seleção de antes",
    );
    confere_tapada(&sessao, escala, cpf, "o CPF, com a seleção em outro lugar");
    assert_eq!(
        pixel_em(&sessao, escala, meio(valor(2))),
        valor2_antes,
        "o valor da mesma linha continua visível"
    );
    sessao.tecla(0, gdk::Key::z, ctrl);

    // Nada sensível, e nenhum texto: só um aviso.
    falso.definir("atraso", "0");
    falso.definir("ocr-caixas.json", &caixas_do_ocr(&area, escala, false));
    esconder.emit_clicked();
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    assert!(anotacoes(&sessao).is_empty());
    assert_eq!(texto_do_aviso(&sessao), t!("captura.ia_nada_sensivel"));
    falso.definir(
        "ocr-caixas.json",
        &json!({ "largura": 10, "altura": 10, "linhas": [] }).to_string(),
    );
    esconder.emit_clicked();
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    assert!(anotacoes(&sessao).is_empty());
    assert_eq!(texto_do_aviso(&sessao), t!("captura.ia_sem_texto"));
    sessao.fechar();
    bombear(100);
}

/// O painel com um destino local: o que ele mostra, onde fica, uma pergunta de atalho, uma digitada, copiar
/// a resposta e Esc no campo.
fn painel_local(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: painel com IA local");
    let pasta = ambiente.pasta.as_str();
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    let area = AREA_DO_PAINEL;
    sessao.pre_selecionar(area, None);
    bombear(300);
    falso.zerar();
    falso.definir("destino.json", LOCAL);
    falso.resposta(RESPOSTA, "visao", LOCAL);

    let [_, _, perguntar, _] = botoes_de_ia(&sessao);
    perguntar.emit_clicked();
    assert!(painel_visivel(&sessao), "o botão abre o painel");
    assert!(
        esperar(5000, || vista_de(&sessao).atalhos_ativos),
        "o destino chegou e liberou os atalhos"
    );
    let v = vista_de(&sessao);
    assert_eq!(
        v.destino,
        t!("captura.ia_destino_local", modelo = MODELO_LOCAL)
    );
    assert_eq!(v.como, t!("captura.ia_responde_visao"));
    assert!(
        v.privacidade.is_empty(),
        "no computador não há aviso de envio"
    );
    assert!(v.campo_ativo && v.erro.is_empty());
    assert_eq!(
        falso.chamadas(),
        ["--ver-imagem-destino"],
        "só olhou para onde iria"
    );
    esperar_desenho(&sessao);
    // O painel cabe na tela e não cobre a seleção nem as barras.
    {
        let j = sessao.janelas.borrow();
        let painel = caixa_de(&j[0].painel.raiz, &j[0].overlay);
        let tela = Retangulo::novo(0.0, 0.0, LARGURA, ALTURA);
        assert!(
            painel.largura > 200.0 && painel.altura > 100.0,
            "{painel:?}"
        );
        assert!(dentro(&painel, &tela), "o painel saiu da tela: {painel:?}");
        assert!(
            !painel.cruza(&area),
            "com lugar ao lado, o painel não cobre a seleção: {painel:?}"
        );
        let ocupados: [(&str, &gtk::Widget); 3] = [
            ("a barra de ações", j[0].barra.raiz.upcast_ref()),
            ("as ferramentas", j[0].ferramentas.raiz.upcast_ref()),
            ("a etiqueta", j[0].etiqueta.upcast_ref()),
        ];
        for (nome, widget) in ocupados {
            if widget.is_visible() {
                assert!(
                    !painel.cruza(&caixa_de(widget, &j[0].overlay)),
                    "o painel cobre {nome}"
                );
            }
        }
    }
    tirar_foto(&sessao, pasta, &ambiente.rotulo("10-painel-local"));

    // Um atalho: a pergunta sai com o texto pronto, sobre a imagem achatada.
    falso.definir("atraso", "0.5");
    atalho(&sessao, Atalho::Resumir).emit_clicked();
    assert!(esperar(3000, || vista_de(&sessao).esperando));
    assert!(
        !vista_de(&sessao).atalhos_ativos,
        "esperando, os atalhos travam"
    );
    assert_eq!(vista_de(&sessao).pergunta, Atalho::Resumir.rotulo());
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    let v = vista_de(&sessao);
    assert!(!v.esperando && v.copiar && v.atalhos_ativos);
    assert!(
        v.resposta.contains("Resumo") && v.resposta.contains("Maria Souza"),
        "{v:?}"
    );
    assert!(
        !v.resposta.contains("**") && !v.resposta.contains('`'),
        "marcas de markdown sobraram: {}",
        v.resposta
    );
    let origem_visao = t!("captura.ia_origem_visao");
    assert!(
        v.origem.contains(MODELO_LOCAL) && v.origem.contains(&*origem_visao),
        "{}",
        v.origem
    );
    let enviada: serde_json::Value =
        serde_json::from_str(&falso.ler("ultima-pergunta.json")).expect("a pergunta é JSON");
    assert_eq!(enviada["pergunta"], Atalho::Resumir.pergunta());
    let recebida = ler_png(&falso.pasta.join("recebida.png"));
    let recorte = sessao.recorte().expect("recorte").expect("seleção");
    assert_eq!(
        (recebida.width(), recebida.height()),
        (recorte.width(), recorte.height()),
        "a pergunta leva só a área escolhida"
    );
    assert!(
        !Path::new(falso.ler("ultimo-caminho.txt").trim()).exists(),
        "o arquivo temporário da pergunta sumiu"
    );
    tirar_foto(&sessao, pasta, &ambiente.rotulo("11-painel-resposta"));

    // Copiar a resposta leva o texto como veio, sem a formatação do painel.
    controles(&sessao).copiar.emit_clicked();
    assert_eq!(texto_copiado().as_deref(), Some(RESPOSTA));
    assert_eq!(texto_do_aviso(&sessao), t!("captura.ia_resposta_copiada"));

    // Uma pergunta digitada: Enter envia, o campo esvazia e a pergunta aparece como a pessoa escreveu.
    falso.definir("atraso", "0");
    falso.resposta("O total é R$ 5.097,40.", "texto", LOCAL);
    let c = controles(&sessao);
    c.campo.set_text("  quanto é o total?  ");
    c.campo.emit_activate();
    assert!(esperar(10_000, || {
        let v = vista_de(&sessao);
        !v.esperando && v.resposta.contains("5.097,40")
    }));
    let v = vista_de(&sessao);
    assert_eq!(v.pergunta, "quanto é o total?");
    assert!(v.campo_texto.is_empty());
    let origem_texto = t!("captura.ia_origem_texto");
    assert!(v.origem.contains(&*origem_texto), "{}", v.origem);
    let enviada: serde_json::Value =
        serde_json::from_str(&falso.ler("ultima-pergunta.json")).expect("a pergunta é JSON");
    assert_eq!(enviada["pergunta"], "quanto é o total?");
    // Uma pergunta em branco não sai.
    let antes = falso.chamadas().len();
    c.campo.set_text("   ");
    c.campo.emit_activate();
    bombear(300);
    assert_eq!(
        falso.chamadas().len(),
        antes,
        "pergunta vazia não chama a IA"
    );

    // Com uma seleção que ocupa quase a tela não há lugar ao lado: o painel entra nela, sem sair da tela.
    let grande = Retangulo::novo(30.0, 100.0, 900.0, 420.0);
    sessao.pre_selecionar(grande, None);
    let onde_esta = || {
        let j = sessao.janelas.borrow();
        caixa_de(&j[0].painel.raiz, &j[0].overlay)
    };
    assert!(
        esperar(5000, || dentro(&onde_esta(), &grande)),
        "sem lugar fora, o painel fica dentro da seleção: {:?}",
        onde_esta()
    );
    let tela = Retangulo::novo(0.0, 0.0, LARGURA, ALTURA);
    assert!(
        dentro(&onde_esta(), &tela),
        "o painel saiu da tela: {:?}",
        onde_esta()
    );
    tirar_foto(
        &sessao,
        pasta,
        &ambiente.rotulo("11b-painel-dentro-da-selecao"),
    );

    // Esc no campo fecha o painel e deixa a captura; o segundo Esc fecha a captura.
    c.campo.grab_focus();
    assert!(esc_no_campo(&c.campo), "o campo tratou o Esc");
    assert!(!painel_visivel(&sessao), "o painel fechou");
    assert!(sessao.ativa(), "a captura continua");
    assert!(
        vista_de(&sessao).resposta.is_empty(),
        "o painel fechado esqueceu a resposta"
    );
    sessao.tecla(0, gdk::Key::Escape, gdk::ModifierType::empty());
    assert!(!sessao.ativa(), "o segundo Esc fecha a captura");
}

/// Na nuvem: o aviso de privacidade aparece antes de tudo, nada sai sem um clique e o clique envia.
fn painel_na_nuvem(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: painel com a nuvem");
    let pasta = ambiente.pasta.as_str();
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    falso.zerar();
    falso.definir("destino.json", NUVEM);
    falso.resposta("Tabela com 5 clientes.", "visao", NUVEM);

    // O botão Traduzir pede a tradução, mas na nuvem ela espera o clique.
    let [_, _, _, traduzir] = botoes_de_ia(&sessao);
    traduzir.emit_clicked();
    assert!(esperar(5000, || vista_de(&sessao).atalhos_ativos));
    bombear(700);
    let v = vista_de(&sessao);
    assert_eq!(
        v.destino,
        t!(
            "captura.ia_destino_nuvem",
            provedor = "OpenAI",
            modelo = "gpt-5.1"
        )
    );
    assert_eq!(
        v.privacidade,
        t!("captura.ia_aviso_nuvem", provedor = "OpenAI")
    );
    assert_eq!(
        v.sugerido,
        Some(Atalho::Traduzir),
        "o atalho pedido vem destacado"
    );
    assert!(
        !falso.chamadas().iter().any(|c| c == "--ver-imagem"),
        "nada foi para a nuvem sem um clique: {:?}",
        falso.chamadas()
    );
    assert!(v.resposta.is_empty() && !v.esperando);
    tirar_foto(&sessao, pasta, &ambiente.rotulo("12-painel-nuvem"));

    // O clique envia.
    atalho(&sessao, Atalho::Traduzir).emit_clicked();
    assert!(esperar(10_000, || {
        let v = vista_de(&sessao);
        v.copiar && !v.esperando
    }));
    assert!(falso.chamadas().iter().any(|c| c == "--ver-imagem"));
    let enviada: serde_json::Value =
        serde_json::from_str(&falso.ler("ultima-pergunta.json")).expect("a pergunta é JSON");
    assert_eq!(enviada["pergunta"], Atalho::Traduzir.pergunta());
    assert_eq!(vista_de(&sessao).sugerido, Some(Atalho::Traduzir));

    // Fechar e abrir de novo esquece a pergunta e o destaque.
    assert!(sessao.fechar_painel_ia());
    traduzir.emit_clicked();
    assert!(esperar(5000, || vista_de(&sessao).atalhos_ativos));
    let v = vista_de(&sessao);
    assert!(v.resposta.is_empty() && v.pergunta.is_empty() && !v.copiar);

    // Mover a seleção mantém o painel (ele acompanha); começar uma seleção nova fecha, porque a conversa era
    // sobre a imagem anterior.
    arrastar(
        &sessao,
        p(200.0, 200.0),
        &[p(205.0, 202.0)],
        p(210.0, 205.0),
        false,
    );
    assert!(
        painel_visivel(&sessao),
        "mover a seleção não fecha o painel"
    );
    arrastar(
        &sessao,
        p(600.0, 420.0),
        &[p(650.0, 450.0)],
        p(720.0, 500.0),
        false,
    );
    assert!(!painel_visivel(&sessao), "uma seleção nova fecha o painel");
    assert!(sessao.ativa());
    sessao.fechar();
    bombear(100);
}

/// Traduzir com IA local envia sozinho, sem outro clique.
fn traduzir_local(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: traduzir com IA local");
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    falso.zerar();
    falso.definir("destino.json", LOCAL);
    falso.resposta("Relatório de vendas — dezembro", "visao", LOCAL);
    let [_, _, _, traduzir] = botoes_de_ia(&sessao);
    traduzir.emit_clicked();
    assert!(esperar(10_000, || {
        let v = vista_de(&sessao);
        v.copiar && !v.esperando
    }));
    let v = vista_de(&sessao);
    assert_eq!(v.pergunta, Atalho::Traduzir.rotulo());
    assert!(v.resposta.contains("Relatório de vendas"));
    assert_eq!(falso.chamadas(), ["--ver-imagem-destino", "--ver-imagem"]);
    let enviada: serde_json::Value =
        serde_json::from_str(&falso.ler("ultima-pergunta.json")).expect("a pergunta é JSON");
    assert_eq!(enviada["pergunta"], Atalho::Traduzir.pergunta());
    sessao.fechar();
    bombear(100);
}

/// A resposta de uma pergunta cujo painel foi fechado não aparece, nem no painel seguinte, e a IA fica livre.
fn resposta_atrasada(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: resposta atrasada");
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    falso.zerar();
    falso.definir("destino.json", LOCAL);
    falso.resposta("Resposta que ninguém vai ler", "visao", LOCAL);
    falso.definir("atraso", "1.0");
    let [_, _, perguntar, _] = botoes_de_ia(&sessao);
    perguntar.emit_clicked();
    assert!(esperar(5000, || vista_de(&sessao).atalhos_ativos));
    atalho(&sessao, Atalho::Descrever).emit_clicked();
    assert!(esperar(3000, || vista_de(&sessao).esperando));
    assert!(sessao.ia_ocupada());

    // O Esc fecha o painel no meio da pergunta: a vez da IA volta na hora.
    sessao.tecla(0, gdk::Key::Escape, gdk::ModifierType::empty());
    assert!(!painel_visivel(&sessao));
    assert!(!sessao.ia_ocupada(), "a pergunta cancelada devolveu a vez");
    assert!(sessao.ativa());
    for botao in botoes_de_ia(&sessao) {
        assert!(botao.is_sensitive());
    }
    bombear(1500);
    assert!(
        !painel_visivel(&sessao),
        "a resposta atrasada não reabre o painel"
    );
    assert!(vista_de(&sessao).resposta.is_empty());

    // Um painel aberto logo depois do cancelamento (a resposta velha ainda a caminho) não recebe a resposta
    // dela. O roteiro espera 1 s para responder; o painel novo abre e fica olhando por mais de 1 s.
    falso.definir("atraso", "1.0");
    atalho_depois_de_abrir(&sessao, &perguntar, Atalho::Descrever);
    sessao.tecla(0, gdk::Key::Escape, gdk::ModifierType::empty());
    assert!(!painel_visivel(&sessao));
    falso.definir("atraso", "0");
    perguntar.emit_clicked();
    assert!(esperar(5000, || vista_de(&sessao).atalhos_ativos));
    bombear(1800);
    let v = vista_de(&sessao);
    assert!(
        v.resposta.is_empty() && v.pergunta.is_empty() && !v.copiar && !v.esperando,
        "a resposta do painel anterior apareceu no novo: {v:?}"
    );
    assert!(!sessao.ia_ocupada());
    sessao.fechar();
    bombear(100);
}

/// Abre o painel pelo botão da barra e pergunta pelo atalho `qual`, esperando a pergunta ficar no ar.
fn atalho_depois_de_abrir(sessao: &Rc<Sessao>, abrir: &gtk::Button, qual: Atalho) {
    abrir.emit_clicked();
    assert!(esperar(5000, || vista_de(sessao).atalhos_ativos));
    atalho(sessao, qual).emit_clicked();
    assert!(esperar(3000, || vista_de(sessao).esperando));
    assert!(sessao.ia_ocupada());
}

/// O destino de um painel fechado, que chega depois de outro aberto, não troca o que o painel novo mostra: a
/// pessoa tem de ler o destino de verdade (principalmente se for a nuvem) antes de enviar.
fn destino_atrasado(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: destino atrasado");
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    falso.zerar();
    // A primeira consulta demora e diz "nuvem"; a segunda é imediata e diz "local".
    falso.definir("destino-1.json", NUVEM);
    falso.definir("atraso-destino-1", "1.0");
    falso.definir("destino-2.json", LOCAL);
    let [_, _, perguntar, _] = botoes_de_ia(&sessao);
    perguntar.emit_clicked();
    bombear(150);
    assert_eq!(vista_de(&sessao).destino, t!("captura.ia_consultando"));
    sessao.tecla(0, gdk::Key::Escape, gdk::ModifierType::empty());
    assert!(!painel_visivel(&sessao));
    perguntar.emit_clicked();
    assert!(esperar(5000, || vista_de(&sessao).atalhos_ativos));
    let local = t!("captura.ia_destino_local", modelo = MODELO_LOCAL).to_string();
    assert_eq!(vista_de(&sessao).destino, local);
    // A consulta velha responde agora ("nuvem"); o painel continua com o destino da consulta nova.
    bombear(1600);
    let v = vista_de(&sessao);
    assert_eq!(
        v.destino, local,
        "o destino velho trocou o do painel novo: {v:?}"
    );
    assert!(v.privacidade.is_empty() && v.atalhos_ativos);
    assert_eq!(
        falso.chamadas(),
        ["--ver-imagem-destino", "--ver-imagem-destino"]
    );
    sessao.fechar();
    bombear(100);
}

/// Sem o `clippit-correct`: a ação avisa em vez de travar e o painel diz o que houve, sem enviar nada.
fn sem_clippit_correct(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: sem clippit-correct");
    let pasta = ambiente.pasta.as_str();
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.usar_correct(ClippitCorrect::com_programa(
        PathBuf::from("/caminho/que/nao/existe/clippit-correct"),
        Vec::new(),
    ));
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    let [ler, _, perguntar, _] = botoes_de_ia(&sessao);
    ler.emit_clicked();
    assert!(esperar(10_000, || !sessao.ia_ocupada()));
    assert_eq!(texto_do_aviso(&sessao), ErroIa::SemPrograma.mensagem());
    assert!(sessao.janelas.borrow()[0].toast.has_css_class("erro"));

    perguntar.emit_clicked();
    assert!(esperar(10_000, || !vista_de(&sessao).erro.is_empty()));
    let v = vista_de(&sessao);
    assert_eq!(v.erro, ErroIa::SemPrograma.mensagem());
    assert!(
        !v.atalhos_ativos && !v.campo_ativo,
        "sem destino, nada é enviado"
    );
    tirar_foto(&sessao, pasta, &ambiente.rotulo("13-painel-sem-programa"));
    sessao.fechar();
    bombear(100);
}

/// Um destino que não deixa enviar (nuvem desligada): o motivo aparece e nada pode ser enviado.
fn destino_bloqueado(ambiente: &Ambiente, falso: &Falso) {
    println!("qa_captura: cenário: destino bloqueado");
    let pasta = ambiente.pasta.as_str();
    let sessao = abrir(ambiente, falso, config_sem_fechar());
    sessao.pre_selecionar(AREA_DO_PAINEL, None);
    bombear(300);
    falso.zerar();
    falso.definir("destino.json", NUVEM_DESLIGADA);
    let [_, _, perguntar, traduzir] = botoes_de_ia(&sessao);
    perguntar.emit_clicked();
    assert!(esperar(5000, || !vista_de(&sessao).privacidade.is_empty()));
    let v = vista_de(&sessao);
    assert!(
        v.privacidade.contains("desligada"),
        "o motivo do backend aparece: {v:?}"
    );
    assert!(!v.atalhos_ativos && !v.campo_ativo);
    // Mesmo forçando os cliques, nada sai.
    let c = controles(&sessao);
    c.campo.set_text("oi");
    c.campo.emit_activate();
    c.enviar.emit_clicked();
    atalho(&sessao, Atalho::Resumir).emit_clicked();
    traduzir.emit_clicked();
    bombear(500);
    assert!(
        !falso.chamadas().iter().any(|c| c == "--ver-imagem"),
        "destino bloqueado: {:?}",
        falso.chamadas()
    );
    tirar_foto(&sessao, pasta, &ambiente.rotulo("14-painel-bloqueado"));
    sessao.fechar();
    bombear(100);
}
