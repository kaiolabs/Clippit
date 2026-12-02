//! Desenhar as anotações com o cairo (e o pango, para o texto).
//!
//! As mesmas funções servem para o que aparece na tela durante a edição e para a imagem que sai
//! (copiar, salvar, IA): o desenho é feito em pixels lógicos e quem chama aplica a escala da imagem.

use super::cor::Cor;
use super::modelo::{Anotacao, OPACIDADE_MARCADOR};
use crate::geometria::{para_pixels, Ponto, Retangulo, RetanguloPx};
use anyhow::{anyhow, Result};
use cairo::{Context, ImageSurface, LineCap, LineJoin, Operator};
use std::f64::consts::TAU;

/// Famílias de fonte do texto, na ordem de preferência (a primeira que existir na máquina).
const FONTE: &str = "Inter, Cantarell, Noto Sans, DejaVu Sans, Sans";

fn usar_cor(cr: &Context, cor: Cor) {
    let (r, g, b, a) = cor.cairo();
    cr.set_source_rgba(r, g, b, a);
}

fn tracar(cr: &Context, espessura: f64, ponta: LineCap, junta: LineJoin) {
    cr.set_line_width(espessura);
    cr.set_line_cap(ponta);
    cr.set_line_join(junta);
}

/// Um caminho que passa pelos pontos amaciando as quinas (curvas até o meio de cada trecho), para o
/// traço à mão livre não sair serrilhado. Não desenha: só monta o caminho.
fn caminho_suave(cr: &Context, pontos: &[Ponto]) {
    let Some((primeiro, resto)) = pontos.split_first() else {
        return;
    };
    cr.move_to(primeiro.x, primeiro.y);
    let Some(ultimo) = resto.last() else {
        return;
    };
    if resto.len() == 1 {
        cr.line_to(ultimo.x, ultimo.y);
        return;
    }
    let mut atual = *primeiro;
    for par in resto.windows(2) {
        let (controle, proximo) = (par[0], par[1]);
        let meio = Ponto::novo(
            (controle.x + proximo.x) / 2.0,
            (controle.y + proximo.y) / 2.0,
        );
        // A curva quadrática vira cúbica: os controles ficam a 2/3 do caminho até o ponto de controle.
        cr.curve_to(
            atual.x + 2.0 / 3.0 * (controle.x - atual.x),
            atual.y + 2.0 / 3.0 * (controle.y - atual.y),
            meio.x + 2.0 / 3.0 * (controle.x - meio.x),
            meio.y + 2.0 / 3.0 * (controle.y - meio.y),
            meio.x,
            meio.y,
        );
        atual = meio;
    }
    cr.line_to(ultimo.x, ultimo.y);
}

fn lapis(cr: &Context, pontos: &[Ponto], cor: Cor, espessura: f64) -> Result<(), cairo::Error> {
    usar_cor(cr, cor);
    match pontos {
        [] => Ok(()),
        // Só um clique: uma bolinha do tamanho do traço.
        [unico] => {
            cr.arc(unico.x, unico.y, espessura / 2.0, 0.0, TAU);
            cr.fill()
        }
        _ => {
            tracar(cr, espessura, LineCap::Round, LineJoin::Round);
            caminho_suave(cr, pontos);
            cr.stroke()
        }
    }
}

fn linha(
    cr: &Context,
    de: Ponto,
    para: Ponto,
    cor: Cor,
    espessura: f64,
) -> Result<(), cairo::Error> {
    usar_cor(cr, cor);
    tracar(cr, espessura, LineCap::Round, LineJoin::Round);
    cr.move_to(de.x, de.y);
    cr.line_to(para.x, para.y);
    cr.stroke()
}

/// O tamanho (px) da ponta da seta: cresce com a espessura, mas nunca passa de 60% da seta.
pub fn tamanho_da_ponta(espessura: f64, comprimento: f64) -> f64 {
    (4.0 * espessura + 8.0).min(0.6 * comprimento)
}

fn seta(
    cr: &Context,
    de: Ponto,
    para: Ponto,
    cor: Cor,
    espessura: f64,
) -> Result<(), cairo::Error> {
    let (dx, dy) = (para.x - de.x, para.y - de.y);
    let comprimento = dx.hypot(dy);
    if comprimento < 1e-6 {
        return Ok(());
    }
    let (ux, uy) = (dx / comprimento, dy / comprimento);
    let ponta = tamanho_da_ponta(espessura, comprimento);
    let base = Ponto::novo(para.x - ux * ponta, para.y - uy * ponta);
    usar_cor(cr, cor);
    // O corpo vai só até a base da ponta, senão o fim arredondado apareceria dos lados dela.
    tracar(cr, espessura, LineCap::Round, LineJoin::Round);
    cr.move_to(de.x, de.y);
    cr.line_to(base.x, base.y);
    cr.stroke()?;
    let meia_largura = ponta * 0.5;
    cr.move_to(para.x, para.y);
    cr.line_to(base.x - uy * meia_largura, base.y + ux * meia_largura);
    cr.line_to(base.x + uy * meia_largura, base.y - ux * meia_largura);
    cr.close_path();
    cr.fill()
}

fn retangulo(
    cr: &Context,
    area: &Retangulo,
    cor: Cor,
    espessura: f64,
    preenchido: bool,
) -> Result<(), cairo::Error> {
    usar_cor(cr, cor);
    if preenchido || cabe_so_o_contorno(area, espessura) {
        cr.rectangle(area.x, area.y, area.largura, area.altura);
        return cr.fill();
    }
    // O contorno fica por dentro da área arrastada: o que se vê é o que se selecionou.
    let recuo = espessura / 2.0;
    tracar(cr, espessura, LineCap::Butt, LineJoin::Miter);
    cr.rectangle(
        area.x + recuo,
        area.y + recuo,
        area.largura - 2.0 * recuo,
        area.altura - 2.0 * recuo,
    );
    cr.stroke()
}

/// Uma área tão fina que o contorno ocuparia ela toda: sem miolo, então vale pintar a área cheia (o
/// contorno por dentro passaria dos limites dela).
fn cabe_so_o_contorno(area: &Retangulo, espessura: f64) -> bool {
    area.largura <= 2.0 * espessura || area.altura <= 2.0 * espessura
}

fn elipse(
    cr: &Context,
    area: &Retangulo,
    cor: Cor,
    espessura: f64,
    preenchido: bool,
) -> Result<(), cairo::Error> {
    usar_cor(cr, cor);
    let cheia = preenchido || cabe_so_o_contorno(area, espessura);
    let recuo = if cheia { 0.0 } else { espessura / 2.0 };
    let rx = area.largura / 2.0 - recuo;
    let ry = area.altura / 2.0 - recuo;
    if rx <= 0.0 || ry <= 0.0 {
        return Ok(());
    }
    cr.save()?;
    cr.translate(area.x + area.largura / 2.0, area.y + area.altura / 2.0);
    cr.scale(rx, ry);
    cr.new_sub_path();
    cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
    cr.restore()?;
    if cheia {
        cr.fill()
    } else {
        tracar(cr, espessura, LineCap::Butt, LineJoin::Round);
        cr.stroke()
    }
}

fn marcador(cr: &Context, pontos: &[Ponto], cor: Cor, largura: f64) -> Result<(), cairo::Error> {
    if pontos.len() < 2 {
        return Ok(());
    }
    let (r, g, b, a) = cor.cairo();
    // Um traço só: onde ele cruza com ele mesmo não escurece duas vezes.
    cr.set_source_rgba(r, g, b, a * OPACIDADE_MARCADOR);
    tracar(cr, largura, LineCap::Butt, LineJoin::Round);
    caminho_suave(cr, pontos);
    cr.stroke()
}

fn descricao_da_fonte(tamanho: f64) -> pango::FontDescription {
    let mut fonte = pango::FontDescription::new();
    fonte.set_family(FONTE);
    fonte.set_weight(pango::Weight::Semibold);
    fonte.set_absolute_size(tamanho * f64::from(pango::SCALE));
    fonte
}

fn layout_do_texto(cr: &Context, texto: &str, tamanho: f64) -> pango::Layout {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(&descricao_da_fonte(tamanho)));
    layout.set_text(texto);
    layout
}

/// Largura e altura (px) que o texto ocupa quando desenhado. É com isto que o campo de digitação ganha o
/// tamanho do texto pronto.
pub fn medir_texto(texto: &str, tamanho: f64) -> (f64, f64) {
    let Ok(superficie) = ImageSurface::create(cairo::Format::ARgb32, 1, 1) else {
        return (0.0, 0.0);
    };
    let Ok(cr) = Context::new(&superficie) else {
        return (0.0, 0.0);
    };
    let (_, logico) = layout_do_texto(&cr, texto, tamanho).extents();
    let escala = f64::from(pango::SCALE);
    (
        f64::from(logico.width()) / escala,
        f64::from(logico.height()) / escala,
    )
}

fn texto(
    cr: &Context,
    pos: Ponto,
    conteudo: &str,
    cor: Cor,
    tamanho: f64,
) -> Result<(), cairo::Error> {
    if conteudo.is_empty() {
        return Ok(());
    }
    usar_cor(cr, cor);
    cr.move_to(pos.x, pos.y);
    pangocairo::functions::show_layout(cr, &layout_do_texto(cr, conteudo, tamanho));
    Ok(())
}

fn passo(
    cr: &Context,
    centro: Ponto,
    numero: u32,
    cor: Cor,
    diametro: f64,
) -> Result<(), cairo::Error> {
    usar_cor(cr, cor);
    cr.arc(centro.x, centro.y, diametro / 2.0, 0.0, TAU);
    cr.fill()?;
    // O número é centrado pelo que se vê dele (a tinta), não pela caixa da linha, que tem folga em cima.
    let layout = layout_do_texto(cr, &numero.to_string(), diametro * 0.55);
    let (tinta, _) = layout.extents();
    let escala = f64::from(pango::SCALE);
    usar_cor(cr, cor.contraste());
    cr.move_to(
        centro.x - (f64::from(tinta.x()) + f64::from(tinta.width()) / 2.0) / escala,
        centro.y - (f64::from(tinta.y()) + f64::from(tinta.height()) / 2.0) / escala,
    );
    pangocairo::functions::show_layout(cr, &layout);
    Ok(())
}

/// As tarjas no contexto, em pixels lógicos. Só para quem desenha por cima de outra coisa que não a imagem
/// final (a borda de uma tarja pode ficar com meio pixel de transparência); a imagem que sai usa [`tarjar`].
fn tarjas(cr: &Context, areas: &[Retangulo]) -> Result<(), cairo::Error> {
    cr.set_source_rgba(0.0, 0.0, 0.0, 1.0);
    for area in areas {
        cr.rectangle(area.x, area.y, area.largura, area.altura);
    }
    cr.fill()
}

/// Desenha a anotação no contexto (em pixels lógicos, com a escala já aplicada pelo chamador). O mosaico
/// não é desenho: mexe nos pixels e fica em [`aplicar`]; aqui ele não faz nada.
pub fn desenhar(cr: &Context, anotacao: &Anotacao) -> Result<(), cairo::Error> {
    cr.save()?;
    let resultado = match anotacao {
        Anotacao::Lapis {
            pontos,
            cor,
            espessura,
        } => lapis(cr, pontos, *cor, *espessura),
        Anotacao::Linha {
            de,
            para,
            cor,
            espessura,
        } => linha(cr, *de, *para, *cor, *espessura),
        Anotacao::Seta {
            de,
            para,
            cor,
            espessura,
        } => seta(cr, *de, *para, *cor, *espessura),
        Anotacao::Retangulo {
            area,
            cor,
            espessura,
            preenchido,
        } => retangulo(cr, area, *cor, *espessura, *preenchido),
        Anotacao::Elipse {
            area,
            cor,
            espessura,
            preenchido,
        } => elipse(cr, area, *cor, *espessura, *preenchido),
        Anotacao::Marcador {
            pontos,
            cor,
            largura,
        } => marcador(cr, pontos, *cor, *largura),
        Anotacao::Texto {
            pos,
            texto: conteudo,
            cor,
            tamanho,
        } => texto(cr, *pos, conteudo, *cor, *tamanho),
        Anotacao::Passo {
            centro,
            numero,
            cor,
            diametro,
        } => passo(cr, *centro, *numero, *cor, *diametro),
        Anotacao::Tarjas { areas } => tarjas(cr, areas),
        Anotacao::Mosaico { .. } => Ok(()),
    };
    cr.restore()?;
    resultado
}

/// Como o desenho aparece enquanto o botão ainda está apertado: igual ao final, menos o mosaico, que
/// vira um retângulo tracejado (os pixels só mudam ao soltar).
pub fn desenhar_previa(cr: &Context, anotacao: &Anotacao) -> Result<(), cairo::Error> {
    let Anotacao::Mosaico { area, .. } = anotacao else {
        return desenhar(cr, anotacao);
    };
    cr.save()?;
    cr.rectangle(area.x, area.y, area.largura, area.altura);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.18);
    cr.fill_preserve()?;
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.7);
    cr.set_line_width(1.0);
    cr.set_dash(&[4.0, 3.0], 0.0);
    cr.stroke_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.9);
    cr.set_dash(&[4.0, 3.0], 3.5);
    cr.stroke()?;
    cr.restore()
}

/// Troca a área por quadrados lisos de `bloco` px de lado, com a média das cores de cada um. Os quadrados
/// partem do canto de cima à esquerda da área; os da borda direita e de baixo podem ficar menores.
pub fn pixelar(superficie: &mut ImageSurface, area: RetanguloPx, bloco: u32) -> Result<()> {
    let bloco = bloco.max(1);
    let passo = superficie.stride().max(0) as usize;
    let largura = superficie.width().max(0) as u32;
    let altura = superficie.height().max(0) as u32;
    let x_fim = area.x.saturating_add(area.largura).min(largura);
    let y_fim = area.y.saturating_add(area.altura).min(altura);
    let mut dados = superficie
        .data()
        .map_err(|e| anyhow!("mexer nos pixels do mosaico: {e}"))?;
    let mut y = area.y;
    while y < y_fim {
        let y2 = y.saturating_add(bloco).min(y_fim);
        let mut x = area.x;
        while x < x_fim {
            let x2 = x.saturating_add(bloco).min(x_fim);
            // Os pixels do cairo já vêm multiplicados pelo alfa, então a média simples é a certa.
            let mut soma = [0u32; 4];
            for linha in y..y2 {
                let inicio = linha as usize * passo + x as usize * 4;
                for pixel in dados[inicio..inicio + (x2 - x) as usize * 4].chunks_exact(4) {
                    for (total, byte) in soma.iter_mut().zip(pixel) {
                        *total += u32::from(*byte);
                    }
                }
            }
            let quantos = (x2 - x) * (y2 - y);
            let media = soma.map(|total| ((total + quantos / 2) / quantos) as u8);
            for linha in y..y2 {
                let inicio = linha as usize * passo + x as usize * 4;
                for pixel in dados[inicio..inicio + (x2 - x) as usize * 4].chunks_exact_mut(4) {
                    pixel.copy_from_slice(&media);
                }
            }
            x = x2;
        }
        y = y2;
    }
    Ok(())
}

/// Cobre as áreas com preto opaco, direto nos pixels da imagem. As bordas arredondam para fora: uma tarja
/// nunca deixa meio pixel do que havia por baixo (uma letra que sobra na ponta de um e-mail ainda lê).
pub fn tarjar(imagem: &mut ImageSurface, areas: &[Retangulo], escala: (f64, f64)) -> Result<()> {
    let (largura, altura) = (f64::from(imagem.width()), f64::from(imagem.height()));
    {
        let cr = Context::new(&*imagem)?;
        cr.set_operator(Operator::Source);
        cr.set_source_rgba(0.0, 0.0, 0.0, 1.0);
        for area in areas {
            let esquerda = (area.x * escala.0).floor().clamp(0.0, largura);
            let topo = (area.y * escala.1).floor().clamp(0.0, altura);
            let direita = (area.direita() * escala.0).ceil().clamp(0.0, largura);
            let baixo = (area.baixo() * escala.1).ceil().clamp(0.0, altura);
            if direita > esquerda && baixo > topo {
                cr.rectangle(esquerda, topo, direita - esquerda, baixo - topo);
            }
        }
        cr.fill()?;
    }
    imagem.flush();
    Ok(())
}

/// Aplica a anotação numa imagem cujos pixels valem `escala` por pixel lógico (telas com escala 2 têm
/// o dobro de pixels). O mosaico e as tarjas mexem nos pixels; o resto é desenhado.
pub fn aplicar(imagem: &mut ImageSurface, anotacao: &Anotacao, escala: (f64, f64)) -> Result<()> {
    if let Anotacao::Tarjas { areas } = anotacao {
        return tarjar(imagem, areas, escala);
    }
    if let Anotacao::Mosaico { area, bloco } = anotacao {
        let (largura, altura) = (imagem.width().max(0) as u32, imagem.height().max(0) as u32);
        let Some(px) = para_pixels(area, escala.0, escala.1, largura, altura) else {
            return Ok(());
        };
        let lado = (bloco * escala.0).round().max(1.0) as u32;
        return pixelar(imagem, px, lado);
    }
    {
        let cr = Context::new(&*imagem)?;
        cr.scale(escala.0, escala.1);
        desenhar(&cr, anotacao)?;
    }
    imagem.flush();
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::anotacao::cor::{AMARELO, PRETO, VERMELHO};
    use crate::captura::imagem::{pixel, superficie_lisa};

    const FUNDO: (u8, u8, u8) = (255, 255, 255);

    fn p(x: f64, y: f64) -> Ponto {
        Ponto::novo(x, y)
    }

    fn pintar(a: &Anotacao) -> ImageSurface {
        let mut s = superficie_lisa(100, 100, FUNDO);
        aplicar(&mut s, a, (1.0, 1.0)).unwrap();
        s
    }

    fn eh_vermelho(s: &ImageSurface, x: usize, y: usize) -> bool {
        pixel(s, x, y) == (255, 59, 48, 255)
    }

    fn eh_fundo(s: &ImageSurface, x: usize, y: usize) -> bool {
        pixel(s, x, y) == (255, 255, 255, 255)
    }

    #[test]
    fn retangulo_preenchido_cobre_a_area_e_so_ela() {
        let s = pintar(&Anotacao::Retangulo {
            area: Retangulo::novo(10.0, 10.0, 30.0, 20.0),
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: true,
        });
        assert!(eh_vermelho(&s, 10, 10));
        assert!(eh_vermelho(&s, 25, 20));
        assert!(eh_vermelho(&s, 39, 29));
        assert!(eh_fundo(&s, 9, 10));
        assert!(eh_fundo(&s, 40, 20));
        assert!(eh_fundo(&s, 25, 30));
    }

    #[test]
    fn retangulo_vazado_deixa_o_miolo_e_fica_dentro_da_area() {
        let s = pintar(&Anotacao::Retangulo {
            area: Retangulo::novo(10.0, 10.0, 40.0, 30.0),
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: false,
        });
        assert!(eh_vermelho(&s, 10, 25), "borda esquerda, de 10 a 14");
        assert!(eh_vermelho(&s, 13, 25));
        assert!(eh_vermelho(&s, 30, 10), "borda de cima");
        assert!(eh_vermelho(&s, 49, 25), "borda direita termina em 50");
        assert!(eh_fundo(&s, 30, 25), "miolo");
        assert!(eh_fundo(&s, 9, 25), "o contorno não passa da área");
        assert!(eh_fundo(&s, 50, 25));
        assert!(eh_fundo(&s, 30, 40));
    }

    #[test]
    fn area_mais_fina_que_o_contorno_vira_area_cheia_sem_passar_dos_limites() {
        let s = pintar(&Anotacao::Retangulo {
            area: Retangulo::novo(10.0, 10.0, 3.0, 40.0),
            cor: VERMELHO,
            espessura: 12.0,
            preenchido: false,
        });
        assert!(eh_vermelho(&s, 10, 30));
        assert!(eh_vermelho(&s, 12, 30));
        assert!(eh_fundo(&s, 13, 30));
        assert!(eh_fundo(&s, 9, 30));

        let e = pintar(&Anotacao::Elipse {
            area: Retangulo::novo(10.0, 10.0, 4.0, 60.0),
            cor: VERMELHO,
            espessura: 12.0,
            preenchido: false,
        });
        assert!(eh_vermelho(&e, 12, 40));
        assert!(eh_fundo(&e, 16, 40));
        assert!(eh_fundo(&e, 8, 40));

        // Sem largura nenhuma não há o que pintar (nem erro).
        let nada = pintar(&Anotacao::Elipse {
            area: Retangulo::novo(10.0, 10.0, 0.0, 30.0),
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: true,
        });
        assert!(eh_fundo(&nada, 10, 25));
    }

    #[test]
    fn linha_pinta_ao_longo_e_so_ao_longo() {
        let s = pintar(&Anotacao::Linha {
            de: p(10.0, 50.0),
            para: p(90.0, 50.0),
            cor: VERMELHO,
            espessura: 4.0,
        });
        assert!(eh_vermelho(&s, 50, 49));
        assert!(eh_vermelho(&s, 50, 50));
        assert!(eh_fundo(&s, 50, 56));
        assert!(eh_fundo(&s, 50, 44));
        assert!(eh_fundo(&s, 5, 50));
    }

    #[test]
    fn seta_tem_ponta_mais_larga_que_o_corpo() {
        let s = pintar(&Anotacao::Seta {
            de: p(10.0, 50.0),
            para: p(90.0, 50.0),
            cor: VERMELHO,
            espessura: 4.0,
        });
        // A ponta mede 4*4+8 = 24 px: vai de x=66 até 90, e tem 12 px de cada lado do eixo na base.
        assert!(eh_vermelho(&s, 40, 50), "corpo");
        assert!(eh_fundo(&s, 40, 45), "o corpo é fino");
        assert!(eh_vermelho(&s, 68, 44), "a ponta é mais larga que o corpo");
        assert!(eh_vermelho(&s, 85, 50), "perto da ponta");
        assert!(eh_fundo(&s, 85, 44), "a ponta afina");
        assert!(eh_fundo(&s, 93, 50), "não passa da ponta");
    }

    #[test]
    fn seta_curta_nao_vira_so_ponta_gigante() {
        assert_eq!(tamanho_da_ponta(4.0, 100.0), 24.0);
        assert!((tamanho_da_ponta(4.0, 20.0) - 12.0).abs() < 1e-9);
        // Seta de comprimento zero não desenha nem dá erro.
        let s = pintar(&Anotacao::Seta {
            de: p(20.0, 20.0),
            para: p(20.0, 20.0),
            cor: VERMELHO,
            espessura: 4.0,
        });
        assert!(eh_fundo(&s, 20, 20));
    }

    #[test]
    fn elipse_vazada_toca_as_bordas_e_deixa_o_centro_e_os_cantos() {
        let s = pintar(&Anotacao::Elipse {
            area: Retangulo::novo(10.0, 10.0, 80.0, 40.0),
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: false,
        });
        assert!(eh_vermelho(&s, 50, 11), "topo");
        assert!(eh_vermelho(&s, 50, 48), "base");
        assert!(eh_vermelho(&s, 11, 30), "esquerda");
        assert!(eh_vermelho(&s, 88, 30), "direita");
        assert!(eh_fundo(&s, 50, 30), "centro");
        assert!(eh_fundo(&s, 12, 12), "canto de fora");
    }

    #[test]
    fn elipse_preenchida_enche_o_meio() {
        let s = pintar(&Anotacao::Elipse {
            area: Retangulo::novo(10.0, 10.0, 80.0, 40.0),
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: true,
        });
        assert!(eh_vermelho(&s, 50, 30));
        assert!(eh_fundo(&s, 12, 12));
    }

    #[test]
    fn lapis_um_clique_deixa_bolinha_e_traco_segue_os_pontos() {
        let bolinha = pintar(&Anotacao::Lapis {
            pontos: vec![p(30.0, 30.0)],
            cor: VERMELHO,
            espessura: 8.0,
        });
        assert!(eh_vermelho(&bolinha, 30, 30));
        assert!(eh_fundo(&bolinha, 40, 30));

        // A quina é amaciada (a curva vai até o meio de cada trecho), então a conferência é feita
        // no meio dos trechos retos e longe deles.
        let traco = pintar(&Anotacao::Lapis {
            pontos: vec![p(10.0, 10.0), p(50.0, 10.0), p(50.0, 50.0)],
            cor: VERMELHO,
            espessura: 4.0,
        });
        assert!(eh_vermelho(&traco, 30, 12), "perto do trecho de cima");
        assert!(eh_vermelho(&traco, 50, 40), "no trecho que desce");
        assert!(eh_fundo(&traco, 10, 50), "longe do traço");
        assert!(eh_fundo(&traco, 30, 30), "dentro da curva não pinta");
    }

    #[test]
    fn marcador_deixa_ver_o_que_estava_por_baixo() {
        let mut s = superficie_lisa(100, 100, (0, 0, 0));
        aplicar(
            &mut s,
            &Anotacao::Marcador {
                pontos: vec![p(10.0, 50.0), p(90.0, 50.0)],
                cor: AMARELO,
                largura: 16.0,
            },
            (1.0, 1.0),
        )
        .unwrap();
        let (r, g, b, a) = pixel(&s, 50, 50);
        // 40% do amarelo (255, 214, 10) por cima do preto.
        assert!((i32::from(r) - 102).abs() <= 2, "r={r}");
        assert!((i32::from(g) - 86).abs() <= 2, "g={g}");
        assert!(b <= 6 && a == 255, "b={b} a={a}");
        assert_eq!(pixel(&s, 50, 70), (0, 0, 0, 255), "fora da faixa");
        assert_eq!(pixel(&s, 5, 50), (0, 0, 0, 255), "a faixa tem ponta reta");
    }

    #[test]
    fn marcador_nao_escurece_duas_vezes_onde_cruza_a_si_mesmo() {
        let mut s = superficie_lisa(100, 100, (0, 0, 0));
        // Uma cruz feita num traço só, com pontos a cada pixel (como o mouse entrega): no meio, o traço
        // passa duas vezes pelo mesmo lugar.
        let mut pontos: Vec<Ponto> = (10..=90).map(|x| p(f64::from(x), 50.0)).collect();
        pontos.extend((10..=90).map(|y| p(50.0, f64::from(y))));
        aplicar(
            &mut s,
            &Anotacao::Marcador {
                pontos,
                cor: AMARELO,
                largura: 12.0,
            },
            (1.0, 1.0),
        )
        .unwrap();
        let so_horizontal = pixel(&s, 30, 50);
        let cruzamento = pixel(&s, 50, 50);
        assert_ne!(so_horizontal, (0, 0, 0, 255), "a faixa existe");
        assert_eq!(
            so_horizontal, cruzamento,
            "uma camada de cor só, mesmo cruzando"
        );
    }

    #[test]
    fn texto_pinta_pixels_na_posicao_pedida() {
        let s = pintar(&Anotacao::Texto {
            pos: p(10.0, 10.0),
            texto: "Hi".into(),
            cor: PRETO,
            tamanho: 24.0,
        });
        let mut tinta = 0;
        for y in 10..40 {
            for x in 10..40 {
                if pixel(&s, x, y) != (255, 255, 255, 255) {
                    tinta += 1;
                }
            }
        }
        assert!(tinta > 30, "o texto devia deixar tinta ({tinta})");
        assert!(eh_fundo(&s, 80, 80));
        assert!(eh_fundo(&s, 2, 2), "nada acima/à esquerda da posição");
    }

    #[test]
    fn texto_vazio_e_medida_de_texto() {
        let s = pintar(&Anotacao::Texto {
            pos: p(10.0, 10.0),
            texto: String::new(),
            cor: PRETO,
            tamanho: 24.0,
        });
        assert!(eh_fundo(&s, 12, 12));
        let (l1, a1) = medir_texto("Hi", 24.0);
        let (l2, a2) = medir_texto("Hi\nHi", 24.0);
        let (l3, _) = medir_texto("Hi Hi Hi", 24.0);
        assert!(l1 > 8.0 && a1 > 15.0, "{l1}x{a1}");
        assert!(a2 > a1 * 1.7, "duas linhas ocupam o dobro da altura");
        assert!((l2 - l1).abs() < 1.0);
        assert!(l3 > l1 * 2.0);
    }

    #[test]
    fn passo_desenha_bolinha_com_o_numero_em_cor_que_se_le() {
        let s = pintar(&Anotacao::Passo {
            centro: p(50.0, 50.0),
            numero: 8,
            cor: VERMELHO,
            diametro: 40.0,
        });
        assert!(eh_vermelho(&s, 34, 50), "dentro da bolinha, fora do número");
        assert!(eh_vermelho(&s, 50, 32));
        assert!(eh_fundo(&s, 50, 25), "fora da bolinha");
        assert!(eh_fundo(&s, 75, 50));
        // O número é branco (contraste do vermelho) e fica no meio.
        let mut claros = 0;
        for y in 40..61 {
            for x in 42..59 {
                if pixel(&s, x, y).1 > 200 {
                    claros += 1;
                }
            }
        }
        assert!(claros > 15, "o número devia aparecer em branco ({claros})");
    }

    #[test]
    fn escala_dois_desenha_nos_pixels_da_imagem() {
        // Imagem de 100x100 pixels para uma área de 50x50 pixels lógicos.
        let mut s = superficie_lisa(100, 100, FUNDO);
        aplicar(
            &mut s,
            &Anotacao::Retangulo {
                area: Retangulo::novo(10.0, 10.0, 20.0, 20.0),
                cor: VERMELHO,
                espessura: 4.0,
                preenchido: true,
            },
            (2.0, 2.0),
        )
        .unwrap();
        assert!(eh_vermelho(&s, 20, 20));
        assert!(eh_vermelho(&s, 59, 59));
        assert!(eh_fundo(&s, 19, 30));
        assert!(eh_fundo(&s, 60, 30));
    }

    /// Imagem em que todo pixel é diferente, para o mosaico ter o que misturar.
    fn imagem_variada(l: i32, a: i32) -> ImageSurface {
        let mut s = ImageSurface::create(cairo::Format::ARgb32, l, a).unwrap();
        let passo = s.stride() as usize;
        {
            let mut d = s.data().unwrap();
            for y in 0..a as usize {
                for x in 0..l as usize {
                    let i = y * passo + x * 4;
                    d[i] = (x * 7 + y * 3) as u8;
                    d[i + 1] = (x * 5 + y * 11) as u8;
                    d[i + 2] = (x * 13 + y * 2) as u8;
                    d[i + 3] = 255;
                }
            }
        }
        s
    }

    fn bytes(s: &mut ImageSurface) -> Vec<u8> {
        s.data().unwrap().to_vec()
    }

    #[test]
    fn mosaico_deixa_cada_bloco_liso_com_a_media_e_nao_toca_fora() {
        let mut s = imagem_variada(64, 64);
        let antes = bytes(&mut s);
        let passo = s.stride() as usize;
        let area = RetanguloPx {
            x: 8,
            y: 8,
            largura: 30,
            altura: 20,
        };
        pixelar(&mut s, area, 8).unwrap();
        let depois = bytes(&mut s);

        // Cada bloco (alinhado ao canto da área) tem um pixel só, igual à média do que havia ali.
        for by in (8..28).step_by(8) {
            for bx in (8..38).step_by(8) {
                let (x2, y2) = ((bx + 8).min(38), (by + 8).min(28));
                let mut soma = [0u32; 4];
                let mut n = 0u32;
                for y in by..y2 {
                    for x in bx..x2 {
                        let i = y * passo + x * 4;
                        for (total, byte) in soma.iter_mut().zip(&antes[i..i + 4]) {
                            *total += u32::from(*byte);
                        }
                        n += 1;
                    }
                }
                let media = soma.map(|t| ((t + n / 2) / n) as u8);
                for y in by..y2 {
                    for x in bx..x2 {
                        assert_eq!(
                            depois[y * passo + x * 4..y * passo + x * 4 + 4],
                            media,
                            "bloco ({bx},{by}) pixel ({x},{y})"
                        );
                    }
                }
            }
        }
        // Fora da área, nada mudou.
        for y in 0..64usize {
            for x in 0..64usize {
                let dentro = (8..38).contains(&x) && (8..28).contains(&y);
                if !dentro {
                    let i = y * passo + x * 4;
                    assert_eq!(depois[i..i + 4], antes[i..i + 4], "({x},{y})");
                }
            }
        }
    }

    #[test]
    fn mosaico_nao_tem_volta_nos_pixels_que_saem() {
        let mut s = imagem_variada(40, 40);
        let antes = bytes(&mut s);
        let passo = s.stride() as usize;
        pixelar(
            &mut s,
            RetanguloPx {
                x: 0,
                y: 0,
                largura: 40,
                altura: 40,
            },
            10,
        )
        .unwrap();
        let depois = bytes(&mut s);
        // Os 100 pixels de um bloco viraram um valor só: o que havia antes não está mais lá.
        let mut valores = std::collections::HashSet::new();
        let mut originais = std::collections::HashSet::new();
        for y in 0..10 {
            for x in 0..10 {
                let i = y * passo + x * 4;
                valores.insert(depois[i..i + 4].to_vec());
                originais.insert(antes[i..i + 4].to_vec());
            }
        }
        assert_eq!(valores.len(), 1);
        assert!(originais.len() > 50);
    }

    #[test]
    fn mosaico_aplicado_pelo_modelo_respeita_a_escala() {
        // Imagem com o dobro de pixels: a área de 10x10 lógicos é 20x20 px, e o bloco de 5 vira 10 px.
        let mut s = imagem_variada(100, 100);
        let antes = bytes(&mut s);
        let passo = s.stride() as usize;
        aplicar(
            &mut s,
            &Anotacao::Mosaico {
                area: Retangulo::novo(10.0, 10.0, 20.0, 20.0),
                bloco: 5.0,
            },
            (2.0, 2.0),
        )
        .unwrap();
        let depois = bytes(&mut s);
        let i = |x: usize, y: usize| y * passo + x * 4;
        // Bloco de 10x10 px a partir de (20,20): liso.
        assert_eq!(
            depois[i(20, 20)..i(20, 20) + 4],
            depois[i(29, 29)..i(29, 29) + 4]
        );
        // O seguinte (30..40) é outro valor.
        assert_ne!(
            depois[i(20, 20)..i(20, 20) + 4],
            depois[i(30, 20)..i(30, 20) + 4]
        );
        // Fora da área (que termina em 60) nada mudou.
        assert_eq!(
            depois[i(60, 30)..i(60, 30) + 4],
            antes[i(60, 30)..i(60, 30) + 4]
        );
        assert_eq!(
            depois[i(19, 30)..i(19, 30) + 4],
            antes[i(19, 30)..i(19, 30) + 4]
        );
    }

    #[test]
    fn mosaico_fora_da_imagem_ou_sem_area_nao_faz_nada_nem_da_erro() {
        let mut s = imagem_variada(20, 20);
        let antes = bytes(&mut s);
        aplicar(
            &mut s,
            &Anotacao::Mosaico {
                area: Retangulo::novo(500.0, 500.0, 30.0, 30.0),
                bloco: 8.0,
            },
            (1.0, 1.0),
        )
        .unwrap();
        pixelar(
            &mut s,
            RetanguloPx {
                x: 15,
                y: 15,
                largura: 100,
                altura: 100,
            },
            8,
        )
        .unwrap();
        let depois = bytes(&mut s);
        let passo = s.stride() as usize;
        // Só o canto (15..20) foi misturado; o resto igual.
        assert_eq!(depois[..passo * 15], antes[..passo * 15]);
    }

    #[test]
    fn previa_do_mosaico_mostra_o_contorno_e_nao_mexe_nos_pixels_dele() {
        let s = superficie_lisa(60, 60, FUNDO);
        {
            let cr = Context::new(&s).unwrap();
            desenhar_previa(
                &cr,
                &Anotacao::Mosaico {
                    area: Retangulo::novo(10.0, 10.0, 30.0, 30.0),
                    bloco: 8.0,
                },
            )
            .unwrap();
        }
        s.flush();
        let no_contorno = (10..40)
            .flat_map(|y| [9usize, 10].map(|x| (x, y)))
            .filter(|&(x, y)| !eh_fundo(&s, x, y))
            .count();
        assert!(
            no_contorno > 8,
            "o contorno tracejado aparece ({no_contorno})"
        );
        assert!(eh_fundo(&s, 5, 5));
    }

    const PRETO_OPACO: (u8, u8, u8, u8) = (0, 0, 0, 255);

    fn tarjas(areas: &[Retangulo]) -> Anotacao {
        Anotacao::Tarjas {
            areas: areas.to_vec(),
        }
    }

    #[test]
    fn tarjas_cobrem_a_area_inteira_com_preto_opaco_e_so_ela() {
        let mut s = imagem_variada(100, 100);
        let antes = bytes(&mut s);
        aplicar(
            &mut s,
            &tarjas(&[Retangulo::novo(10.0, 10.0, 30.0, 20.0)]),
            (1.0, 1.0),
        )
        .unwrap();
        for (x, y) in [(10, 10), (39, 29), (25, 20), (10, 29), (39, 10)] {
            assert_eq!(pixel(&s, x, y), PRETO_OPACO, "({x}, {y}) dentro da tarja");
        }
        // Um pixel para fora em cada lado continua como era.
        let passo = s.stride() as usize;
        let depois = bytes(&mut s);
        for (x, y) in [(9, 10), (40, 10), (10, 9), (10, 30), (39, 30), (9, 29)] {
            let i = y * passo + x * 4;
            assert_eq!(
                depois[i..i + 4],
                antes[i..i + 4],
                "({x}, {y}) fora da tarja"
            );
        }
    }

    #[test]
    fn tarjas_arredondam_para_fora_com_escala_fracionada() {
        // 10,4 px lógicos * 1,5 = 15,6 e 20,4 * 1,5 = 30,6: a tarja vai de 15 a 31 (exclusive), sem pixel
        // cinza nas bordas, que deixaria a ponta de uma letra legível.
        let mut s = superficie_lisa(60, 60, FUNDO);
        aplicar(
            &mut s,
            &tarjas(&[Retangulo::novo(10.4, 10.4, 10.0, 10.0)]),
            (1.5, 1.5),
        )
        .unwrap();
        for (x, y) in [(15, 15), (30, 30), (15, 30), (30, 15), (22, 22)] {
            assert_eq!(pixel(&s, x, y), PRETO_OPACO, "({x}, {y})");
        }
        for (x, y) in [(14, 20), (31, 20), (20, 14), (20, 31)] {
            assert!(eh_fundo(&s, x, y), "({x}, {y}) fica intacto");
        }
    }

    #[test]
    fn tarja_que_acaba_no_meio_de_um_pixel_leva_o_pixel_inteiro() {
        // Termina em 20,2 nos dois eixos: o pixel 20 tem 20% dentro da área e precisa ficar preto também.
        let mut s = superficie_lisa(40, 40, FUNDO);
        aplicar(
            &mut s,
            &tarjas(&[Retangulo::novo(10.0, 10.0, 10.2, 10.2)]),
            (1.0, 1.0),
        )
        .unwrap();
        assert_eq!(pixel(&s, 20, 15), PRETO_OPACO, "pixel da borda direita");
        assert_eq!(pixel(&s, 15, 20), PRETO_OPACO, "pixel da borda de baixo");
        assert_eq!(pixel(&s, 20, 20), PRETO_OPACO, "pixel do canto");
        assert!(eh_fundo(&s, 21, 15));
        assert!(eh_fundo(&s, 15, 21));
    }

    #[test]
    fn tarjas_trocam_o_que_havia_e_nao_misturam() {
        let mut s = superficie_lisa(40, 40, (200, 100, 50));
        aplicar(
            &mut s,
            &tarjas(&[Retangulo::novo(5.0, 5.0, 10.0, 10.0)]),
            (1.0, 1.0),
        )
        .unwrap();
        assert_eq!(pixel(&s, 8, 8), PRETO_OPACO);
        assert_eq!(pixel(&s, 20, 20), (200, 100, 50, 255));
    }

    #[test]
    fn varias_tarjas_de_uma_vez_cada_uma_no_seu_lugar() {
        let mut s = superficie_lisa(80, 40, FUNDO);
        aplicar(
            &mut s,
            &tarjas(&[
                Retangulo::novo(5.0, 5.0, 10.0, 10.0),
                Retangulo::novo(50.0, 20.0, 20.0, 10.0),
            ]),
            (1.0, 1.0),
        )
        .unwrap();
        assert_eq!(pixel(&s, 10, 10), PRETO_OPACO);
        assert_eq!(pixel(&s, 60, 25), PRETO_OPACO);
        assert!(eh_fundo(&s, 30, 15), "entre as duas nada muda");
    }

    #[test]
    fn tarja_que_passa_da_borda_e_cortada_e_a_de_fora_nao_faz_nada() {
        let mut s = superficie_lisa(40, 40, FUNDO);
        aplicar(
            &mut s,
            &tarjas(&[
                Retangulo::novo(30.0, 30.0, 100.0, 100.0),
                Retangulo::novo(-20.0, -20.0, 25.0, 25.0),
                Retangulo::novo(500.0, 500.0, 10.0, 10.0),
                Retangulo::novo(10.0, 10.0, 0.0, 10.0),
            ]),
            (1.0, 1.0),
        )
        .unwrap();
        assert_eq!(pixel(&s, 39, 39), PRETO_OPACO);
        assert_eq!(pixel(&s, 30, 30), PRETO_OPACO);
        assert_eq!(pixel(&s, 0, 0), PRETO_OPACO);
        assert_eq!(pixel(&s, 4, 4), PRETO_OPACO);
        assert!(eh_fundo(&s, 5, 5));
        assert!(eh_fundo(&s, 10, 15), "largura zero não desenha nada");
    }

    #[test]
    fn tarjas_sem_areas_deixam_a_imagem_como_esta() {
        let mut s = imagem_variada(20, 20);
        let antes = bytes(&mut s);
        aplicar(&mut s, &tarjas(&[]), (2.0, 2.0)).unwrap();
        assert_eq!(bytes(&mut s), antes);
    }
}
