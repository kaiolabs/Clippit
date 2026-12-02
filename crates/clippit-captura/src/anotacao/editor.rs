//! A imagem de um monitor com as anotações por cima: lista, desfazer, refazer e a imagem final.

use super::desenho;
use super::modelo::Anotacao;
use crate::captura::imagem::recortar;
use crate::geometria::RetanguloPx;
use anyhow::Result;
use cairo::{Context, Format, ImageSurface, Operator};

pub struct Editor {
    /// A imagem congelada, sem nada por cima. Nunca é alterada: é daqui que o desfazer recomeça.
    base: ImageSurface,
    /// A imagem com as anotações já desenhadas. Só existe depois da primeira anotação; sem ela, a
    /// imagem que sai é a própria base (sem gastar uma cópia).
    composito: Option<ImageSurface>,
    /// Pixels da imagem por pixel lógico, em cada eixo.
    escala: (f64, f64),
    anotacoes: Vec<Anotacao>,
    refeitas: Vec<Anotacao>,
}

fn copia_de(base: &ImageSurface) -> Result<ImageSurface> {
    let copia = ImageSurface::create(Format::ARgb32, base.width(), base.height())?;
    {
        let cr = Context::new(&copia)?;
        cr.set_operator(Operator::Source);
        cr.set_source_surface(base, 0.0, 0.0)?;
        cr.paint()?;
    }
    copia.flush();
    Ok(copia)
}

impl Editor {
    pub fn novo(base: ImageSurface, escala: (f64, f64)) -> Self {
        Self {
            base,
            composito: None,
            escala,
            anotacoes: Vec::new(),
            refeitas: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn anotacoes(&self) -> &[Anotacao] {
        &self.anotacoes
    }

    pub fn vazio(&self) -> bool {
        self.anotacoes.is_empty()
    }

    pub fn pode_desfazer(&self) -> bool {
        !self.anotacoes.is_empty()
    }

    pub fn pode_refazer(&self) -> bool {
        !self.refeitas.is_empty()
    }

    /// A imagem como ela sai agora: com as anotações (e os mosaicos) já aplicadas.
    pub fn imagem(&self) -> &ImageSurface {
        self.composito.as_ref().unwrap_or(&self.base)
    }

    /// A mesma imagem de [`Editor::imagem`], para quem precisa ler os pixels (virar textura da tela).
    /// Só vale a pena chamar com anotações: sem elas a imagem é a base, que outros também seguram.
    pub fn imagem_mut(&mut self) -> &mut ImageSurface {
        match self.composito {
            Some(ref mut composito) => composito,
            None => &mut self.base,
        }
    }

    /// O próximo número da bolinha numerada: um a mais que o maior que existe.
    pub fn proximo_passo(&self) -> u32 {
        self.anotacoes
            .iter()
            .filter_map(Anotacao::numero_do_passo)
            .max()
            .map_or(1, |n| n.saturating_add(1))
    }

    fn aplicar_no_composito(&mut self, anotacao: &Anotacao) -> Result<()> {
        if self.composito.is_none() {
            self.composito = Some(copia_de(&self.base)?);
        }
        let escala = self.escala;
        if let Some(composito) = self.composito.as_mut() {
            desenho::aplicar(composito, anotacao, escala)?;
        }
        Ok(())
    }

    /// Desenha a anotação em cima do que já existe e apaga o que havia para refazer.
    pub fn adicionar(&mut self, anotacao: Anotacao) -> Result<()> {
        self.aplicar_no_composito(&anotacao)?;
        self.anotacoes.push(anotacao);
        self.refeitas.clear();
        Ok(())
    }

    /// Recomeça da base e repete tudo que sobrou (o mosaico não tem como ser "tirado" de cima).
    fn refazer_do_zero(&mut self) -> Result<()> {
        self.composito = None;
        let lista = std::mem::take(&mut self.anotacoes);
        let mut resultado = Ok(());
        for anotacao in &lista {
            if let Err(erro) = self.aplicar_no_composito(anotacao) {
                resultado = Err(erro);
                break;
            }
        }
        self.anotacoes = lista;
        resultado
    }

    /// Tira a última anotação. `false` se não havia nenhuma.
    pub fn desfazer(&mut self) -> Result<bool> {
        let Some(anotacao) = self.anotacoes.pop() else {
            return Ok(false);
        };
        self.refeitas.push(anotacao);
        self.refazer_do_zero()?;
        Ok(true)
    }

    /// Põe de volta a última anotação desfeita. `false` se não havia nenhuma.
    pub fn refazer(&mut self) -> Result<bool> {
        let Some(anotacao) = self.refeitas.pop() else {
            return Ok(false);
        };
        self.aplicar_no_composito(&anotacao)?;
        self.anotacoes.push(anotacao);
        Ok(true)
    }

    /// Uma cópia só com a área `area` da imagem final (com as anotações).
    pub fn recortar(&self, area: RetanguloPx) -> Result<ImageSurface> {
        recortar(self.imagem(), area)
    }

    /// Troca a lista de anotações por outra (a que vem de `--anotacoes`), desenhando todas.
    pub fn definir(&mut self, anotacoes: Vec<Anotacao>) -> Result<()> {
        self.anotacoes = anotacoes;
        self.refeitas.clear();
        self.refazer_do_zero()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::anotacao::cor::{AMARELO, VERMELHO};
    use crate::captura::imagem::{pixel, superficie_lisa};
    use crate::geometria::{Ponto, Retangulo};

    fn editor() -> Editor {
        Editor::novo(superficie_lisa(100, 100, (255, 255, 255)), (1.0, 1.0))
    }

    fn quadrado(x: f64, y: f64, lado: f64) -> Anotacao {
        Anotacao::Retangulo {
            area: Retangulo::novo(x, y, lado, lado),
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: true,
        }
    }

    fn passo(n: u32) -> Anotacao {
        Anotacao::Passo {
            centro: Ponto::novo(50.0, 50.0),
            numero: n,
            cor: VERMELHO,
            diametro: 20.0,
        }
    }

    const BRANCO: (u8, u8, u8, u8) = (255, 255, 255, 255);
    const VERMELHO_NO_PIXEL: (u8, u8, u8, u8) = (255, 59, 48, 255);

    #[test]
    fn sem_anotacoes_a_imagem_e_a_propria_base() {
        let e = editor();
        assert!(e.vazio() && !e.pode_desfazer() && !e.pode_refazer());
        assert_eq!(pixel(e.imagem(), 20, 20), BRANCO);
        assert_eq!(e.proximo_passo(), 1);
    }

    #[test]
    fn adicionar_desenha_no_composito_e_deixa_a_base_intacta() {
        let mut e = editor();
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        assert_eq!(pixel(e.imagem(), 20, 20), VERMELHO_NO_PIXEL);
        assert_eq!(pixel(&e.base, 20, 20), BRANCO, "a base não muda nunca");
        assert_eq!(e.anotacoes().len(), 1);
        assert!(e.pode_desfazer());
    }

    #[test]
    fn desfazer_volta_a_imagem_de_antes_e_refazer_repoe() {
        let mut e = editor();
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        e.adicionar(quadrado(50.0, 50.0, 20.0)).unwrap();
        assert_eq!(pixel(e.imagem(), 60, 60), VERMELHO_NO_PIXEL);

        assert!(e.desfazer().unwrap());
        assert_eq!(pixel(e.imagem(), 60, 60), BRANCO, "o segundo sumiu");
        assert_eq!(
            pixel(e.imagem(), 20, 20),
            VERMELHO_NO_PIXEL,
            "o primeiro ficou"
        );
        assert!(e.pode_refazer());

        assert!(e.desfazer().unwrap());
        assert_eq!(pixel(e.imagem(), 20, 20), BRANCO);
        assert!(!e.pode_desfazer());
        assert!(!e.desfazer().unwrap(), "nada mais para desfazer");

        assert!(e.refazer().unwrap());
        assert!(e.refazer().unwrap());
        assert_eq!(pixel(e.imagem(), 20, 20), VERMELHO_NO_PIXEL);
        assert_eq!(pixel(e.imagem(), 60, 60), VERMELHO_NO_PIXEL);
        assert!(!e.refazer().unwrap(), "nada mais para refazer");
        assert_eq!(e.anotacoes().len(), 2);
    }

    #[test]
    fn desenhar_de_novo_apaga_o_que_havia_para_refazer() {
        let mut e = editor();
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        e.desfazer().unwrap();
        assert!(e.pode_refazer());
        e.adicionar(quadrado(50.0, 50.0, 20.0)).unwrap();
        assert!(!e.pode_refazer());
        assert_eq!(pixel(e.imagem(), 20, 20), BRANCO);
    }

    #[test]
    fn passos_contam_a_partir_do_que_existe() {
        let mut e = editor();
        assert_eq!(e.proximo_passo(), 1);
        e.adicionar(passo(1)).unwrap();
        e.adicionar(quadrado(0.0, 0.0, 5.0)).unwrap();
        e.adicionar(passo(2)).unwrap();
        assert_eq!(e.proximo_passo(), 3);
        e.desfazer().unwrap();
        e.desfazer().unwrap();
        assert_eq!(
            e.proximo_passo(),
            2,
            "sem o quadrado nem o 2, o próximo é o 2"
        );
        e.refazer().unwrap();
        assert_eq!(e.proximo_passo(), 2);
    }

    #[test]
    fn mosaico_mistura_o_que_ja_estava_desenhado_por_baixo() {
        let mut e = editor();
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        e.adicionar(Anotacao::Mosaico {
            area: Retangulo::novo(0.0, 0.0, 40.0, 40.0),
            bloco: 40.0,
        })
        .unwrap();
        // Um bloco só de 40x40, com 400 dos 1600 pixels vermelhos: nem branco nem vermelho.
        let meio = pixel(e.imagem(), 5, 5);
        assert_eq!(meio, pixel(e.imagem(), 35, 35), "bloco liso");
        assert_ne!(meio, BRANCO);
        assert_ne!(meio, VERMELHO_NO_PIXEL);
        // Desfazer o mosaico traz o quadrado vermelho de volta (é desfazer, não "ler" o mosaico).
        e.desfazer().unwrap();
        assert_eq!(pixel(e.imagem(), 20, 20), VERMELHO_NO_PIXEL);
        assert_eq!(pixel(e.imagem(), 5, 5), BRANCO);
    }

    #[test]
    fn tarjas_de_um_lote_voltam_juntas_com_um_desfazer() {
        let mut e = editor();
        e.adicionar(Anotacao::Tarjas {
            areas: vec![
                Retangulo::novo(10.0, 10.0, 20.0, 10.0),
                Retangulo::novo(50.0, 60.0, 30.0, 10.0),
            ],
        })
        .unwrap();
        assert_eq!(pixel(e.imagem(), 15, 15), (0, 0, 0, 255));
        assert_eq!(pixel(e.imagem(), 60, 65), (0, 0, 0, 255));
        assert_eq!(e.anotacoes().len(), 1, "o lote é uma anotação só");

        assert!(e.desfazer().unwrap());
        assert_eq!(pixel(e.imagem(), 15, 15), BRANCO);
        assert_eq!(pixel(e.imagem(), 60, 65), BRANCO);
        assert!(e.vazio());

        assert!(e.refazer().unwrap());
        assert_eq!(pixel(e.imagem(), 15, 15), (0, 0, 0, 255));
        assert_eq!(pixel(e.imagem(), 60, 65), (0, 0, 0, 255));
    }

    #[test]
    fn tarja_por_cima_de_um_desenho_esconde_o_desenho_e_desfazer_o_traz_de_volta() {
        let mut e = editor();
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        e.adicionar(Anotacao::Tarjas {
            areas: vec![Retangulo::novo(0.0, 0.0, 40.0, 40.0)],
        })
        .unwrap();
        assert_eq!(pixel(e.imagem(), 20, 20), (0, 0, 0, 255));
        e.desfazer().unwrap();
        assert_eq!(pixel(e.imagem(), 20, 20), VERMELHO_NO_PIXEL);
    }

    #[test]
    fn recorte_sai_com_as_anotacoes_e_no_tamanho_pedido() {
        let mut e = editor();
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        let corte = e
            .recortar(RetanguloPx {
                x: 5,
                y: 5,
                largura: 30,
                altura: 30,
            })
            .unwrap();
        assert_eq!((corte.width(), corte.height()), (30, 30));
        assert_eq!(
            pixel(&corte, 10, 10),
            VERMELHO_NO_PIXEL,
            "(15,15) da imagem"
        );
        assert_eq!(pixel(&corte, 1, 1), BRANCO);
    }

    #[test]
    fn recorte_em_tela_com_escala_dois_pega_os_pixels_certos() {
        // Imagem de 200x200 pixels para 100x100 pixels lógicos.
        let mut e = Editor::novo(superficie_lisa(200, 200, (255, 255, 255)), (2.0, 2.0));
        e.adicionar(quadrado(10.0, 10.0, 20.0)).unwrap();
        assert_eq!(pixel(e.imagem(), 20, 20), VERMELHO_NO_PIXEL);
        assert_eq!(pixel(e.imagem(), 59, 59), VERMELHO_NO_PIXEL);
        assert_eq!(pixel(e.imagem(), 61, 61), BRANCO);
        let corte = e
            .recortar(RetanguloPx {
                x: 20,
                y: 20,
                largura: 40,
                altura: 40,
            })
            .unwrap();
        assert_eq!((corte.width(), corte.height()), (40, 40));
        assert_eq!(pixel(&corte, 0, 0), VERMELHO_NO_PIXEL);
        assert_eq!(pixel(&corte, 39, 39), VERMELHO_NO_PIXEL);
    }

    #[test]
    fn definir_carrega_uma_lista_pronta_e_desfaz_normalmente() {
        let mut e = editor();
        e.definir(vec![quadrado(10.0, 10.0, 20.0), quadrado(50.0, 50.0, 20.0)])
            .unwrap();
        assert_eq!(e.anotacoes().len(), 2);
        assert_eq!(pixel(e.imagem(), 60, 60), VERMELHO_NO_PIXEL);
        e.desfazer().unwrap();
        assert_eq!(pixel(e.imagem(), 60, 60), BRANCO);
    }

    #[test]
    fn marcador_translucido_nao_acumula_ao_desfazer_e_refazer() {
        let marcador = || Anotacao::Marcador {
            pontos: vec![Ponto::novo(10.0, 50.0), Ponto::novo(90.0, 50.0)],
            cor: AMARELO,
            largura: 16.0,
        };
        let mut e = editor();
        e.adicionar(marcador()).unwrap();
        let uma_vez = pixel(e.imagem(), 50, 50);
        e.desfazer().unwrap();
        e.refazer().unwrap();
        assert_eq!(pixel(e.imagem(), 50, 50), uma_vez);
        e.adicionar(marcador()).unwrap();
        assert_ne!(
            pixel(e.imagem(), 50, 50),
            uma_vez,
            "duas anotações, duas camadas"
        );
    }
}
