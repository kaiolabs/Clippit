//! Ler, recortar e gravar imagens com o cairo (sem GTK, para testar sem tela).

use crate::geometria::RetanguloPx;
use anyhow::{anyhow, Context, Result};
use cairo::{Context as Cairo, Format, ImageSurface, Operator};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Lê um PNG para uma superfície do cairo (ARGB32).
pub fn carregar_png(caminho: &Path) -> Result<ImageSurface> {
    let arquivo = File::open(caminho).with_context(|| format!("abrir {}", caminho.display()))?;
    ImageSurface::create_from_png(&mut BufReader::new(arquivo))
        .map_err(|e| anyhow!("{} não é um PNG válido: {e}", caminho.display()))
}

/// Pixels RGBA (um byte por canal, sem pré-multiplicar) numa superfície do cairo.
pub fn superficie_de_rgba(largura: u32, altura: u32, rgba: &[u8]) -> Result<ImageSurface> {
    let (l, a) = (largura as usize, altura as usize);
    if rgba.len() != l * a * 4 {
        return Err(anyhow!(
            "{} bytes não formam uma imagem {largura}x{altura} RGBA",
            rgba.len()
        ));
    }
    let mut superficie = ImageSurface::create(
        Format::ARgb32,
        i32::try_from(largura).context("largura grande demais")?,
        i32::try_from(altura).context("altura grande demais")?,
    )?;
    let passo = superficie.stride().max(0) as usize;
    {
        let mut dados = superficie
            .data()
            .map_err(|e| anyhow!("escrever os pixels: {e}"))?;
        for y in 0..a {
            for x in 0..l {
                let origem = (y * l + x) * 4;
                let (r, g, b, alfa) = (
                    rgba[origem],
                    rgba[origem + 1],
                    rgba[origem + 2],
                    rgba[origem + 3],
                );
                let pre = |c: u8| ((u32::from(c) * u32::from(alfa) + 127) / 255) as u8;
                let destino = y * passo + x * 4;
                // ARGB32 do cairo é B, G, R, A em little-endian, com as cores já multiplicadas pelo alfa.
                dados[destino] = pre(b);
                dados[destino + 1] = pre(g);
                dados[destino + 2] = pre(r);
                dados[destino + 3] = alfa;
            }
        }
    }
    superficie.mark_dirty();
    Ok(superficie)
}

/// Lê PNG direto no cairo e qualquer outro formato (JPEG, WebP…) pela biblioteca `image`.
pub fn carregar_imagem(caminho: &Path) -> Result<ImageSurface> {
    let eh_png = caminho
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if eh_png {
        return carregar_png(caminho);
    }
    let decodificada = image::open(caminho)
        .with_context(|| format!("abrir {}", caminho.display()))?
        .to_rgba8();
    superficie_de_rgba(
        decodificada.width(),
        decodificada.height(),
        decodificada.as_raw(),
    )
}

/// Uma cópia só com a área `r` da imagem.
pub fn recortar(origem: &ImageSurface, r: RetanguloPx) -> Result<ImageSurface> {
    let largura = i32::try_from(r.largura).context("largura grande demais")?;
    let altura = i32::try_from(r.altura).context("altura grande demais")?;
    if r.x.saturating_add(r.largura) > origem.width().max(0) as u32
        || r.y.saturating_add(r.altura) > origem.height().max(0) as u32
    {
        return Err(anyhow!(
            "o recorte {}x{}+{}+{} passa do tamanho da imagem ({}x{})",
            r.largura,
            r.altura,
            r.x,
            r.y,
            origem.width(),
            origem.height()
        ));
    }
    let destino = ImageSurface::create(Format::ARgb32, largura, altura)?;
    {
        let cr = Cairo::new(&destino)?;
        cr.set_operator(Operator::Source);
        cr.set_source_surface(origem, -f64::from(r.x), -f64::from(r.y))?;
        cr.paint()?;
    }
    destino.flush();
    Ok(destino)
}

/// O PNG da superfície, em memória.
pub fn png_bytes(superficie: &ImageSurface) -> Result<Vec<u8>> {
    let mut saida = Vec::new();
    superficie
        .write_to_png(&mut saida)
        .map_err(|e| anyhow!("gerar o PNG: {e}"))?;
    Ok(saida)
}

/// O JPEG da superfície (fundo branco onde houver transparência).
pub fn jpg_bytes(superficie: &ImageSurface, qualidade: u8) -> Result<Vec<u8>> {
    let (largura, altura) = (superficie.width(), superficie.height());
    let mut chata = ImageSurface::create(Format::Rgb24, largura, altura)?;
    {
        let cr = Cairo::new(&chata)?;
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.paint()?;
        cr.set_source_surface(superficie, 0.0, 0.0)?;
        cr.paint()?;
    }
    chata.flush();
    let passo = chata.stride().max(0) as usize;
    let dados = chata
        .data()
        .map_err(|e| anyhow!("ler os pixels para o JPEG: {e}"))?;
    // Rgb24 do cairo são 4 bytes por pixel na ordem B, G, R, X (little-endian).
    let mut rgb = Vec::with_capacity(largura as usize * altura as usize * 3);
    for linha in 0..altura as usize {
        let inicio = linha * passo;
        for pixel in dados[inicio..inicio + largura as usize * 4].chunks_exact(4) {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    let mut saida = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut saida, qualidade.clamp(1, 100))
        .encode(
            &rgb,
            largura as u32,
            altura as u32,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| anyhow!("gerar o JPEG: {e}"))?;
    Ok(saida)
}

/// Um quadrado de cor lisa, para os testes e para o modo sem tela.
#[cfg(test)]
pub fn superficie_lisa(largura: i32, altura: i32, rgb: (u8, u8, u8)) -> ImageSurface {
    let s = ImageSurface::create(Format::ARgb32, largura, altura).unwrap();
    {
        let cr = Cairo::new(&s).unwrap();
        cr.set_source_rgb(
            f64::from(rgb.0) / 255.0,
            f64::from(rgb.1) / 255.0,
            f64::from(rgb.2) / 255.0,
        );
        cr.paint().unwrap();
    }
    s.flush();
    s
}

/// O pixel (x, y) como (r, g, b, a) sem pré-multiplicar, para os testes.
#[cfg(test)]
pub fn pixel(superficie: &ImageSurface, x: usize, y: usize) -> (u8, u8, u8, u8) {
    let mut copia =
        ImageSurface::create(Format::ARgb32, superficie.width(), superficie.height()).unwrap();
    {
        let cr = Cairo::new(&copia).unwrap();
        cr.set_operator(Operator::Source);
        cr.set_source_surface(superficie, 0.0, 0.0).unwrap();
        cr.paint().unwrap();
    }
    copia.flush();
    let passo = copia.stride() as usize;
    let dados = copia.data().unwrap();
    let i = y * passo + x * 4;
    let (b, g, r, a) = (dados[i], dados[i + 1], dados[i + 2], dados[i + 3]);
    if a == 0 || a == 255 {
        return (r, g, b, a);
    }
    let desfaz = |v: u8| ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
    (desfaz(r), desfaz(g), desfaz(b), a)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_de_teste(nome: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("clippit-captura-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn png_ida_e_volta_mantem_tamanho_e_cor() {
        let original = superficie_lisa(40, 30, (200, 40, 10));
        let bytes = png_bytes(&original).unwrap();
        assert_eq!(&bytes[..4], b"\x89PNG");

        let pasta = pasta_de_teste("png");
        let arquivo = pasta.join("a.png");
        std::fs::write(&arquivo, &bytes).unwrap();
        let lida = carregar_png(&arquivo).unwrap();
        assert_eq!((lida.width(), lida.height()), (40, 30));
        assert_eq!(pixel(&lida, 5, 5), (200, 40, 10, 255));
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn carregar_arquivo_inexistente_ou_estragado_da_erro_claro() {
        let pasta = pasta_de_teste("ruim");
        let erro = carregar_png(&pasta.join("nao-existe.png")).err().unwrap();
        assert!(erro.to_string().contains("abrir"), "{erro}");
        let estragado = pasta.join("lixo.png");
        std::fs::write(&estragado, b"isso nao e png").unwrap();
        let erro = carregar_png(&estragado).err().unwrap();
        assert!(erro.to_string().contains("não é um PNG"), "{erro}");
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn recortar_copia_so_a_area_pedida() {
        let origem = superficie_lisa(100, 80, (10, 20, 30));
        {
            let cr = Cairo::new(&origem).unwrap();
            cr.set_source_rgb(1.0, 0.0, 0.0);
            cr.rectangle(20.0, 10.0, 30.0, 20.0);
            cr.fill().unwrap();
        }
        origem.flush();
        let area = RetanguloPx {
            x: 20,
            y: 10,
            largura: 30,
            altura: 20,
        };
        let corte = recortar(&origem, area).unwrap();
        assert_eq!((corte.width(), corte.height()), (30, 20));
        assert_eq!(pixel(&corte, 0, 0), (255, 0, 0, 255));
        assert_eq!(pixel(&corte, 29, 19), (255, 0, 0, 255));

        let vizinho = recortar(
            &origem,
            RetanguloPx {
                x: 50,
                y: 10,
                largura: 10,
                altura: 10,
            },
        )
        .unwrap();
        assert_eq!(pixel(&vizinho, 0, 0), (10, 20, 30, 255), "fora do vermelho");
    }

    #[test]
    fn recortar_alem_da_imagem_da_erro_em_vez_de_pintar_vazio() {
        let origem = superficie_lisa(100, 80, (0, 0, 0));
        let erro = recortar(
            &origem,
            RetanguloPx {
                x: 90,
                y: 0,
                largura: 20,
                altura: 10,
            },
        )
        .err()
        .unwrap();
        assert!(erro.to_string().contains("passa do tamanho"), "{erro}");
    }

    #[test]
    fn jpeg_sai_valido_e_com_o_mesmo_tamanho() {
        let origem = superficie_lisa(64, 48, (0, 120, 255));
        let bytes = jpg_bytes(&origem, 90).unwrap();
        assert_eq!(&bytes[..2], &[0xff, 0xd8], "assinatura do JPEG");
        let lida = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!((lida.width(), lida.height()), (64, 48));
        let p = lida.get_pixel(10, 10);
        assert!(p[2] > 200 && p[1] > 90 && p[1] < 150 && p[0] < 40, "{p:?}");
    }

    #[test]
    fn rgba_vira_superficie_com_as_cores_certas_e_pre_multiplicadas() {
        // 2x1: vermelho opaco e azul pela metade.
        let rgba = [255, 0, 0, 255, 0, 0, 255, 128];
        let s = superficie_de_rgba(2, 1, &rgba).unwrap();
        assert_eq!(pixel(&s, 0, 0), (255, 0, 0, 255));
        let (r, g, b, a) = pixel(&s, 1, 0);
        assert_eq!((r, g, a), (0, 0, 128));
        assert!(
            b >= 254,
            "azul tem que voltar a ~255 depois de desfazer o alfa: {b}"
        );
    }

    #[test]
    fn rgba_com_tamanho_errado_da_erro() {
        assert!(superficie_de_rgba(2, 2, &[0; 15]).is_err());
    }

    #[test]
    fn carregar_imagem_le_jpeg_e_png() {
        let pasta = pasta_de_teste("qualquer");
        let origem = superficie_lisa(32, 24, (255, 0, 0));

        let png = pasta.join("a.PNG");
        std::fs::write(&png, png_bytes(&origem).unwrap()).unwrap();
        let lida = carregar_imagem(&png).unwrap();
        assert_eq!((lida.width(), lida.height()), (32, 24));

        let jpg = pasta.join("b.jpg");
        std::fs::write(&jpg, jpg_bytes(&origem, 95).unwrap()).unwrap();
        let lida = carregar_imagem(&jpg).unwrap();
        assert_eq!((lida.width(), lida.height()), (32, 24));
        let (r, g, b, a) = pixel(&lida, 10, 10);
        assert!(
            r > 230 && g < 30 && b < 30 && a == 255,
            "{:?}",
            (r, g, b, a)
        );
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn jpeg_poe_fundo_branco_onde_era_transparente() {
        let transparente = ImageSurface::create(Format::ARgb32, 8, 8).unwrap();
        let bytes = jpg_bytes(&transparente, 95).unwrap();
        let lida = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let p = lida.get_pixel(4, 4);
        assert!(p[0] > 245 && p[1] > 245 && p[2] > 245, "{p:?}");
    }
}
