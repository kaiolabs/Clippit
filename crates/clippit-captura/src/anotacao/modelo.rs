//! O que se pode desenhar por cima da captura e como um gesto do mouse vira um desenho.
//!
//! Tudo em pixels lógicos do monitor (os mesmos da seleção), sem GTK aqui dentro. Quem desenha de
//! verdade é `desenho`; quem guarda a lista e o desfazer é `editor`.

use super::cor::{Cor, AMARELO, VERMELHO};
use crate::geometria::{Ponto, Retangulo};
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_4;

pub const ESPESSURA_MINIMA: f64 = 1.0;
pub const ESPESSURA_MAXIMA: f64 = 24.0;
/// Menor deslocamento (px) para um traço virar desenho; menos que isso foi só um clique.
const MINIMO_DO_GESTO: f64 = 2.0;
/// Opacidade do marca-texto: deixa ver (e ler) o que está por baixo.
pub const OPACIDADE_MARCADOR: f64 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ferramenta {
    /// Sem desenhar: arrastar mexe na seleção.
    #[default]
    Selecionar,
    Lapis,
    Linha,
    Seta,
    Retangulo,
    Elipse,
    Marcador,
    Texto,
    Mosaico,
    Passos,
}

impl Ferramenta {
    pub const TODAS: [Ferramenta; 10] = [
        Ferramenta::Selecionar,
        Ferramenta::Lapis,
        Ferramenta::Linha,
        Ferramenta::Seta,
        Ferramenta::Retangulo,
        Ferramenta::Elipse,
        Ferramenta::Marcador,
        Ferramenta::Texto,
        Ferramenta::Mosaico,
        Ferramenta::Passos,
    ];

    /// A tecla que escolhe a ferramenta (sem Ctrl).
    pub fn tecla(self) -> char {
        match self {
            Ferramenta::Selecionar => 'v',
            Ferramenta::Lapis => 'p',
            Ferramenta::Linha => 'l',
            Ferramenta::Seta => 'a',
            Ferramenta::Retangulo => 'r',
            Ferramenta::Elipse => 'e',
            Ferramenta::Marcador => 'h',
            Ferramenta::Texto => 't',
            Ferramenta::Mosaico => 'm',
            Ferramenta::Passos => 'n',
        }
    }

    pub fn da_tecla(tecla: char) -> Option<Self> {
        let minuscula = tecla.to_ascii_lowercase();
        Self::TODAS.into_iter().find(|f| f.tecla() == minuscula)
    }

    /// Desenha por cima da imagem (todas menos `Selecionar`).
    pub fn desenha(self) -> bool {
        self != Ferramenta::Selecionar
    }

    /// Esta ferramenta usa a opção "preenchido".
    pub fn aceita_preenchimento(self) -> bool {
        matches!(self, Ferramenta::Retangulo | Ferramenta::Elipse)
    }
}

/// Cor, espessura e preenchimento que valem para o próximo desenho.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Estilo {
    pub cor: Cor,
    pub espessura: f64,
    pub preenchido: bool,
}

impl Default for Estilo {
    fn default() -> Self {
        Self {
            cor: VERMELHO,
            espessura: 4.0,
            preenchido: false,
        }
    }
}

impl Estilo {
    pub fn com_espessura(self, espessura: f64) -> Self {
        Self {
            espessura: espessura.clamp(ESPESSURA_MINIMA, ESPESSURA_MAXIMA),
            ..self
        }
    }

    /// Altura da letra do texto (px): cresce com a espessura.
    pub fn tamanho_do_texto(&self) -> f64 {
        (12.0 + 2.5 * self.espessura).round()
    }

    /// Diâmetro da bolinha numerada (px).
    pub fn diametro_do_passo(&self) -> f64 {
        (18.0 + 2.5 * self.espessura).round()
    }

    /// Largura da faixa do marca-texto (px): sempre mais grossa que o lápis.
    pub fn largura_do_marcador(&self) -> f64 {
        (self.espessura * 4.0).clamp(12.0, 64.0)
    }

    /// Lado (px) de cada quadrado do mosaico.
    pub fn bloco_do_mosaico(&self) -> f64 {
        (self.espessura * 2.5).clamp(8.0, 48.0)
    }
}

/// A cor que o marca-texto usa quando a pessoa ainda não escolheu nenhuma: o vermelho padrão dos outros
/// traços não parece marca-texto.
pub fn cor_padrao_do_marcador() -> Cor {
    AMARELO
}

/// Uma coisa desenhada por cima da imagem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Anotacao {
    Lapis {
        pontos: Vec<Ponto>,
        cor: Cor,
        espessura: f64,
    },
    Linha {
        de: Ponto,
        para: Ponto,
        cor: Cor,
        espessura: f64,
    },
    Seta {
        de: Ponto,
        para: Ponto,
        cor: Cor,
        espessura: f64,
    },
    Retangulo {
        area: Retangulo,
        cor: Cor,
        espessura: f64,
        #[serde(default)]
        preenchido: bool,
    },
    Elipse {
        area: Retangulo,
        cor: Cor,
        espessura: f64,
        #[serde(default)]
        preenchido: bool,
    },
    /// Faixa translúcida; `largura` é a espessura da faixa.
    Marcador {
        pontos: Vec<Ponto>,
        cor: Cor,
        largura: f64,
    },
    /// `pos` é o canto de cima à esquerda do texto; `tamanho` é a altura da letra.
    Texto {
        pos: Ponto,
        texto: String,
        cor: Cor,
        tamanho: f64,
    },
    /// Troca o que está na área por quadrados lisos de `bloco` px de lado. Não tem volta: depois de
    /// aplicado, os pixels originais não existem mais na imagem que sai.
    Mosaico { area: Retangulo, bloco: f64 },
    /// Tapa as áreas com preto liso e opaco (esconder dados sensíveis). Como o mosaico, não tem volta na imagem
    /// que sai: os pixels de baixo deixam de existir. É uma anotação só para o lote inteiro, então desfazer
    /// devolve todas de uma vez.
    Tarjas { areas: Vec<Retangulo> },
    /// Bolinha numerada.
    Passo {
        centro: Ponto,
        numero: u32,
        cor: Cor,
        diametro: f64,
    },
}

impl Anotacao {
    /// O número da bolinha, se for uma.
    pub fn numero_do_passo(&self) -> Option<u32> {
        match self {
            Anotacao::Passo { numero, .. } => Some(*numero),
            _ => None,
        }
    }
}

fn distancia(a: Ponto, b: Ponto) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// `para` com o ângulo arredondado para múltiplos de 45° (Shift), sem sair do `limite`.
fn encaixar_em_45(de: Ponto, para: Ponto, limite: &Retangulo) -> Ponto {
    let (dx, dy) = (para.x - de.x, para.y - de.y);
    let comprimento = dx.hypot(dy);
    if comprimento < 1e-9 {
        return para;
    }
    let angulo = ((dy.atan2(dx) / FRAC_PI_4).round()) * FRAC_PI_4;
    let (cos, sin) = (angulo.cos(), angulo.sin());
    // O quanto dá para andar nessa direção antes de bater na borda.
    let folga = |delta: f64, de: f64, minimo: f64, maximo: f64| {
        if delta > 1e-9 {
            (maximo - de) / delta
        } else if delta < -1e-9 {
            (minimo - de) / delta
        } else {
            f64::INFINITY
        }
    };
    let cabe = folga(cos, de.x, limite.x, limite.direita())
        .min(folga(sin, de.y, limite.y, limite.baixo()))
        .max(0.0);
    let comprimento = comprimento.min(cabe);
    Ponto::novo(de.x + comprimento * cos, de.y + comprimento * sin)
}

/// O canto oposto que faz do retângulo (ou da elipse) um quadrado (um círculo), sem sair do `limite`.
fn quadrar(de: Ponto, para: Ponto, limite: &Retangulo) -> Ponto {
    let (dx, dy) = (para.x - de.x, para.y - de.y);
    let (sx, sy) = (
        if dx < 0.0 { -1.0 } else { 1.0 },
        if dy < 0.0 { -1.0 } else { 1.0 },
    );
    let lado = dx.abs().max(dy.abs());
    let ate_x = if sx > 0.0 {
        limite.direita() - de.x
    } else {
        de.x - limite.x
    };
    let ate_y = if sy > 0.0 {
        limite.baixo() - de.y
    } else {
        de.y - limite.y
    };
    let lado = lado.min(ate_x).min(ate_y).max(0.0);
    Ponto::novo(de.x + sx * lado, de.y + sy * lado)
}

/// O desenho enquanto o botão do mouse ainda está apertado.
#[derive(Debug, Clone)]
pub struct Rascunho {
    ferramenta: Ferramenta,
    estilo: Estilo,
    inicio: Ponto,
    /// Todos os pontos por onde o mouse passou (só o lápis e o marca-texto usam).
    pontos: Vec<Ponto>,
    atual: Ponto,
    /// Shift apertado: linhas em múltiplos de 45°, formas quadradas.
    restringir: bool,
    limite: Retangulo,
}

impl Rascunho {
    /// `limite` é a seleção: o mouse não desenha fora dela.
    pub fn novo(ferramenta: Ferramenta, estilo: Estilo, inicio: Ponto, limite: Retangulo) -> Self {
        let inicio = limite.limitar_ponto(inicio);
        Self {
            ferramenta,
            estilo,
            inicio,
            pontos: vec![inicio],
            atual: inicio,
            restringir: false,
            limite,
        }
    }

    pub fn ferramenta(&self) -> Ferramenta {
        self.ferramenta
    }

    /// Onde o botão foi apertado (já dentro da seleção).
    pub fn inicio(&self) -> Ponto {
        self.inicio
    }

    pub fn mover(&mut self, ponto: Ponto, restringir: bool) {
        let ponto = self.limite.limitar_ponto(ponto);
        self.atual = ponto;
        self.restringir = restringir;
        if matches!(self.ferramenta, Ferramenta::Lapis | Ferramenta::Marcador)
            && self
                .pontos
                .last()
                .is_none_or(|ultimo| distancia(*ultimo, ponto) >= 1.0)
        {
            self.pontos.push(ponto);
        }
    }

    /// O desenho como está agora; `None` enquanto o gesto ainda é só um clique.
    pub fn anotacao(&self) -> Option<Anotacao> {
        let Estilo {
            cor,
            espessura,
            preenchido,
        } = self.estilo;
        let fim = if self.restringir {
            match self.ferramenta {
                Ferramenta::Linha | Ferramenta::Seta | Ferramenta::Lapis | Ferramenta::Marcador => {
                    encaixar_em_45(self.inicio, self.atual, &self.limite)
                }
                Ferramenta::Retangulo | Ferramenta::Elipse | Ferramenta::Mosaico => {
                    quadrar(self.inicio, self.atual, &self.limite)
                }
                _ => self.atual,
            }
        } else {
            self.atual
        };
        let longe = distancia(self.inicio, fim) >= MINIMO_DO_GESTO;
        let area = Retangulo::de_pontos(self.inicio, fim);
        let area_ok = area.largura >= MINIMO_DO_GESTO || area.altura >= MINIMO_DO_GESTO;
        match self.ferramenta {
            Ferramenta::Lapis => {
                let pontos = if self.restringir {
                    vec![self.inicio, fim]
                } else {
                    self.pontos.clone()
                };
                Some(Anotacao::Lapis {
                    pontos,
                    cor,
                    espessura,
                })
            }
            Ferramenta::Linha => longe.then_some(Anotacao::Linha {
                de: self.inicio,
                para: fim,
                cor,
                espessura,
            }),
            Ferramenta::Seta => longe.then_some(Anotacao::Seta {
                de: self.inicio,
                para: fim,
                cor,
                espessura,
            }),
            Ferramenta::Retangulo => area_ok.then_some(Anotacao::Retangulo {
                area,
                cor,
                espessura,
                preenchido,
            }),
            Ferramenta::Elipse => area_ok.then_some(Anotacao::Elipse {
                area,
                cor,
                espessura,
                preenchido,
            }),
            Ferramenta::Marcador => {
                let pontos = if self.restringir {
                    vec![self.inicio, fim]
                } else {
                    self.pontos.clone()
                };
                (longe || pontos.len() > 1).then_some(Anotacao::Marcador {
                    pontos,
                    cor,
                    largura: self.estilo.largura_do_marcador(),
                })
            }
            Ferramenta::Mosaico => area_ok.then_some(Anotacao::Mosaico {
                area,
                bloco: self.estilo.bloco_do_mosaico(),
            }),
            Ferramenta::Selecionar | Ferramenta::Texto | Ferramenta::Passos => None,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const SEL: Retangulo = Retangulo::novo(100.0, 100.0, 400.0, 300.0);

    fn p(x: f64, y: f64) -> Ponto {
        Ponto::novo(x, y)
    }

    fn rascunho(ferramenta: Ferramenta, inicio: Ponto) -> Rascunho {
        Rascunho::novo(ferramenta, Estilo::default(), inicio, SEL)
    }

    #[test]
    fn cada_ferramenta_tem_a_sua_tecla_e_ela_volta() {
        let mut vistas = Vec::new();
        for f in Ferramenta::TODAS {
            assert_eq!(Ferramenta::da_tecla(f.tecla()), Some(f));
            assert_eq!(
                Ferramenta::da_tecla(f.tecla().to_ascii_uppercase()),
                Some(f)
            );
            assert!(
                !vistas.contains(&f.tecla()),
                "tecla repetida: {}",
                f.tecla()
            );
            vistas.push(f.tecla());
        }
        assert_eq!(Ferramenta::da_tecla('z'), None);
        assert!(!Ferramenta::Selecionar.desenha());
        assert!(Ferramenta::Mosaico.desenha());
    }

    #[test]
    fn so_retangulo_e_elipse_aceitam_preenchimento() {
        for f in Ferramenta::TODAS {
            let esperado = matches!(f, Ferramenta::Retangulo | Ferramenta::Elipse);
            assert_eq!(f.aceita_preenchimento(), esperado, "{f:?}");
        }
    }

    #[test]
    fn espessura_fica_entre_os_limites_e_os_tamanhos_derivados_acompanham() {
        let fino = Estilo::default().com_espessura(-5.0);
        let grosso = Estilo::default().com_espessura(500.0);
        assert_eq!(fino.espessura, ESPESSURA_MINIMA);
        assert_eq!(grosso.espessura, ESPESSURA_MAXIMA);
        assert!(grosso.tamanho_do_texto() > fino.tamanho_do_texto());
        assert!(grosso.diametro_do_passo() > fino.diametro_do_passo());
        assert!(grosso.largura_do_marcador() > fino.largura_do_marcador());
        assert!(grosso.bloco_do_mosaico() > fino.bloco_do_mosaico());
        let padrao = Estilo::default();
        assert_eq!(padrao.tamanho_do_texto(), 22.0);
        assert_eq!(padrao.largura_do_marcador(), 16.0);
        assert_eq!(padrao.bloco_do_mosaico(), 10.0);
    }

    #[test]
    fn um_clique_nao_faz_linha_nem_forma() {
        for f in [
            Ferramenta::Linha,
            Ferramenta::Seta,
            Ferramenta::Retangulo,
            Ferramenta::Elipse,
            Ferramenta::Marcador,
            Ferramenta::Mosaico,
        ] {
            let mut r = rascunho(f, p(200.0, 200.0));
            r.mover(p(200.5, 200.5), false);
            assert_eq!(r.anotacao(), None, "{f:?}");
        }
    }

    #[test]
    fn um_clique_com_o_lapis_deixa_um_ponto() {
        let r = rascunho(Ferramenta::Lapis, p(200.0, 200.0));
        let Some(Anotacao::Lapis { pontos, .. }) = r.anotacao() else {
            panic!("o lápis devia deixar um ponto");
        };
        assert_eq!(pontos, vec![p(200.0, 200.0)]);
    }

    #[test]
    fn lapis_junta_os_pontos_sem_repetir_os_colados() {
        let mut r = rascunho(Ferramenta::Lapis, p(200.0, 200.0));
        r.mover(p(200.3, 200.2), false);
        r.mover(p(210.0, 205.0), false);
        r.mover(p(210.4, 205.1), false);
        r.mover(p(230.0, 220.0), false);
        let Some(Anotacao::Lapis { pontos, .. }) = r.anotacao() else {
            panic!("faltou o traço");
        };
        assert_eq!(
            pontos,
            vec![p(200.0, 200.0), p(210.0, 205.0), p(230.0, 220.0)]
        );
    }

    #[test]
    fn o_mouse_nao_desenha_fora_da_selecao() {
        let mut r = rascunho(Ferramenta::Retangulo, p(50.0, 50.0));
        r.mover(p(900.0, 900.0), false);
        let Some(Anotacao::Retangulo { area, .. }) = r.anotacao() else {
            panic!("faltou o retângulo");
        };
        assert_eq!(
            area,
            SEL.interseccao(&Retangulo::novo(100.0, 100.0, 400.0, 300.0))
        );
    }

    #[test]
    fn arrastar_para_tras_ainda_forma_o_retangulo() {
        let mut r = rascunho(Ferramenta::Retangulo, p(300.0, 300.0));
        r.mover(p(250.0, 220.0), false);
        let Some(Anotacao::Retangulo { area, .. }) = r.anotacao() else {
            panic!("faltou o retângulo");
        };
        assert_eq!(area, Retangulo::novo(250.0, 220.0, 50.0, 80.0));
    }

    #[test]
    fn shift_encaixa_a_linha_em_multiplos_de_45_graus() {
        let mut r = rascunho(Ferramenta::Linha, p(200.0, 200.0));
        r.mover(p(300.0, 210.0), true);
        let Some(Anotacao::Linha { de, para, .. }) = r.anotacao() else {
            panic!("faltou a linha");
        };
        assert_eq!(de, p(200.0, 200.0));
        assert!((para.y - 200.0).abs() < 1e-6, "ficou horizontal: {para:?}");
        assert!(para.x > 295.0);

        r.mover(p(230.0, 335.0), true);
        let Some(Anotacao::Linha { para, .. }) = r.anotacao() else {
            panic!("faltou a linha");
        };
        assert!((para.x - 200.0).abs() < 1e-6, "ficou vertical: {para:?}");

        r.mover(p(300.0, 290.0), true);
        let Some(Anotacao::Linha { para, .. }) = r.anotacao() else {
            panic!("faltou a linha");
        };
        assert!(
            ((para.x - 200.0).abs() - (para.y - 200.0).abs()).abs() < 1e-6,
            "ficou na diagonal: {para:?}"
        );
    }

    #[test]
    fn shift_nao_empurra_a_linha_para_fora_da_selecao() {
        let mut r = rascunho(Ferramenta::Seta, p(480.0, 390.0));
        r.mover(p(499.0, 399.0), true);
        let Some(Anotacao::Seta { para, .. }) = r.anotacao() else {
            panic!("faltou a seta");
        };
        assert!(
            para.x <= SEL.direita() + 1e-9 && para.y <= SEL.baixo() + 1e-9,
            "{para:?}"
        );
    }

    #[test]
    fn shift_faz_quadrado_e_circulo() {
        let mut r = rascunho(Ferramenta::Elipse, p(200.0, 200.0));
        r.mover(p(300.0, 240.0), true);
        let Some(Anotacao::Elipse { area, .. }) = r.anotacao() else {
            panic!("faltou a elipse");
        };
        assert_eq!((area.largura, area.altura), (100.0, 100.0));
        // Para cima e para a esquerda também.
        r.mover(p(150.0, 180.0), true);
        let Some(Anotacao::Elipse { area, .. }) = r.anotacao() else {
            panic!("faltou a elipse");
        };
        assert_eq!((area.largura, area.altura), (50.0, 50.0));
        assert_eq!((area.x, area.y), (150.0, 150.0));
    }

    #[test]
    fn quadrado_com_shift_respeita_o_limite_da_selecao() {
        let mut r = rascunho(Ferramenta::Retangulo, p(450.0, 150.0));
        r.mover(p(499.0, 399.0), true);
        let Some(Anotacao::Retangulo { area, .. }) = r.anotacao() else {
            panic!("faltou o retângulo");
        };
        assert_eq!(area.largura, area.altura);
        assert!(area.direita() <= SEL.direita() + 1e-9);
        assert!(area.baixo() <= SEL.baixo() + 1e-9);
    }

    #[test]
    fn marcador_e_mosaico_usam_a_espessura_do_estilo() {
        let estilo = Estilo::default().com_espessura(10.0);
        let mut m = Rascunho::novo(Ferramenta::Marcador, estilo, p(150.0, 150.0), SEL);
        m.mover(p(300.0, 152.0), false);
        let Some(Anotacao::Marcador { largura, .. }) = m.anotacao() else {
            panic!("faltou o marca-texto");
        };
        assert_eq!(largura, 40.0);
        let mut mo = Rascunho::novo(Ferramenta::Mosaico, estilo, p(150.0, 150.0), SEL);
        mo.mover(p(300.0, 250.0), false);
        let Some(Anotacao::Mosaico { bloco, area }) = mo.anotacao() else {
            panic!("faltou o mosaico");
        };
        assert_eq!(bloco, 25.0);
        assert_eq!((area.largura, area.altura), (150.0, 100.0));
    }

    #[test]
    fn texto_e_passos_nao_nascem_de_arrasto() {
        for f in [
            Ferramenta::Texto,
            Ferramenta::Passos,
            Ferramenta::Selecionar,
        ] {
            let mut r = rascunho(f, p(200.0, 200.0));
            r.mover(p(300.0, 300.0), false);
            assert_eq!(r.anotacao(), None);
        }
    }

    #[test]
    fn json_das_anotacoes_vai_e_volta() {
        let lista = vec![
            Anotacao::Seta {
                de: p(1.0, 2.0),
                para: p(30.0, 40.0),
                cor: VERMELHO,
                espessura: 4.0,
            },
            Anotacao::Retangulo {
                area: Retangulo::novo(5.0, 6.0, 70.0, 80.0),
                cor: AMARELO,
                espessura: 2.0,
                preenchido: true,
            },
            Anotacao::Texto {
                pos: p(9.0, 9.0),
                texto: "olá\nmundo".into(),
                cor: super::super::cor::PRETO,
                tamanho: 22.0,
            },
            Anotacao::Mosaico {
                area: Retangulo::novo(0.0, 0.0, 10.0, 10.0),
                bloco: 8.0,
            },
            Anotacao::Tarjas {
                areas: vec![
                    Retangulo::novo(1.0, 2.0, 30.0, 12.0),
                    Retangulo::novo(40.0, 2.0, 30.0, 12.0),
                ],
            },
            Anotacao::Passo {
                centro: p(3.0, 4.0),
                numero: 2,
                cor: VERMELHO,
                diametro: 28.0,
            },
        ];
        let json = serde_json::to_string(&lista).unwrap();
        assert!(json.contains("\"tipo\":\"tarjas\""), "{json}");
        assert!(json.contains("\"tipo\":\"seta\""), "{json}");
        let volta: Vec<Anotacao> = serde_json::from_str(&json).unwrap();
        assert_eq!(volta, lista);
    }

    #[test]
    fn preenchido_e_opcional_no_json() {
        let json = r##"[{"tipo":"retangulo","area":{"x":1,"y":2,"largura":3,"altura":4},"cor":"#ff0000","espessura":2}]"##;
        let lista: Vec<Anotacao> = serde_json::from_str(json).unwrap();
        assert!(matches!(
            lista[0],
            Anotacao::Retangulo {
                preenchido: false,
                ..
            }
        ));
    }
}
