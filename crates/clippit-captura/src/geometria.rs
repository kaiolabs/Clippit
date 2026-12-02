//! Geometria da captura: retângulos, alças, o gesto de seleção e o posicionamento das barras.
//!
//! Tudo em pixels lógicos da janela de um monitor (o que o GTK entrega nos eventos) e sem GTK aqui dentro,
//! para poder testar sem tela. A conversão para os pixels da imagem congelada fica em [`para_pixels`].

use serde::{Deserialize, Serialize};

/// Folga (px) em volta de uma alça em que o clique ainda conta como "peguei a alça".
pub const RAIO_ALCA: f64 = 8.0;
/// Menor lado (px) de uma seleção ao soltar o mouse; menos que isso foi só um clique, não uma área.
pub const MINIMO: f64 = 4.0;
/// Distância (px) entre a seleção e as barras que ficam junto dela.
pub const MARGEM_BARRA: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Ponto {
    pub x: f64,
    pub y: f64,
}

impl Ponto {
    pub const fn novo(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Retangulo {
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
}

impl Retangulo {
    pub const fn novo(x: f64, y: f64, largura: f64, altura: f64) -> Self {
        Self {
            x,
            y,
            largura,
            altura,
        }
    }

    /// O retângulo que vai de um canto a outro, em qualquer direção do arrasto.
    pub fn de_pontos(a: Ponto, b: Ponto) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            largura: (a.x - b.x).abs(),
            altura: (a.y - b.y).abs(),
        }
    }

    pub fn direita(&self) -> f64 {
        self.x + self.largura
    }

    pub fn baixo(&self) -> f64 {
        self.y + self.altura
    }

    pub fn contem(&self, p: Ponto) -> bool {
        p.x >= self.x && p.x <= self.direita() && p.y >= self.y && p.y <= self.baixo()
    }

    /// A parte comum aos dois; com largura e altura zero quando não se tocam.
    pub fn interseccao(&self, outro: &Retangulo) -> Retangulo {
        let x = self.x.max(outro.x);
        let y = self.y.max(outro.y);
        let direita = self.direita().min(outro.direita());
        let baixo = self.baixo().min(outro.baixo());
        Retangulo::novo(x, y, (direita - x).max(0.0), (baixo - y).max(0.0))
    }

    /// Se os dois têm área em comum (encostar na borda não conta).
    pub fn cruza(&self, outro: &Retangulo) -> bool {
        self.x < outro.direita()
            && outro.x < self.direita()
            && self.y < outro.baixo()
            && outro.y < self.baixo()
    }

    /// O ponto mais próximo de `p` que ainda está dentro do retângulo.
    pub fn limitar_ponto(&self, p: Ponto) -> Ponto {
        Ponto::novo(
            p.x.clamp(self.x, self.direita()),
            p.y.clamp(self.y, self.baixo()),
        )
    }

    /// O mesmo tamanho, andando `dx`/`dy`, sem sair de `limite`.
    pub fn deslocado_dentro(&self, dx: f64, dy: f64, limite: &Retangulo) -> Retangulo {
        let max_x = (limite.direita() - self.largura).max(limite.x);
        let max_y = (limite.baixo() - self.altura).max(limite.y);
        Retangulo {
            x: (self.x + dx).clamp(limite.x, max_x),
            y: (self.y + dy).clamp(limite.y, max_y),
            ..*self
        }
    }

    pub fn menor_que(&self, minimo: f64) -> bool {
        self.largura < minimo || self.altura < minimo
    }
}

/// O menor retângulo que cobre todos (a área total de vários monitores). Vazio se a lista for vazia.
pub fn uniao_de(retangulos: &[Retangulo]) -> Retangulo {
    let mut iter = retangulos.iter();
    let Some(primeiro) = iter.next() else {
        return Retangulo::default();
    };
    let (mut x0, mut y0, mut x1, mut y1) =
        (primeiro.x, primeiro.y, primeiro.direita(), primeiro.baixo());
    for r in iter {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.direita());
        y1 = y1.max(r.baixo());
    }
    Retangulo::novo(x0, y0, x1 - x0, y1 - y0)
}

/// Um retângulo em pixels inteiros da imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetanguloPx {
    pub x: u32,
    pub y: u32,
    pub largura: u32,
    pub altura: u32,
}

/// Passa uma área em pixels lógicos para pixels da imagem. Arredonda as bordas (e não a origem mais o
/// tamanho), assim duas áreas vizinhas continuam se encaixando em telas com escala fracionada (1,25, 1,5).
/// `None` se, depois de cortada nos limites da imagem, sobrar menos de 1 px.
pub fn para_pixels(
    area: &Retangulo,
    escala_x: f64,
    escala_y: f64,
    largura_img: u32,
    altura_img: u32,
) -> Option<RetanguloPx> {
    let limitar = |v: f64, max: u32| (v.round()).clamp(0.0, f64::from(max));
    let x0 = limitar(area.x * escala_x, largura_img);
    let y0 = limitar(area.y * escala_y, altura_img);
    let x1 = limitar(area.direita() * escala_x, largura_img);
    let y1 = limitar(area.baixo() * escala_y, altura_img);
    let (largura, altura) = (x1 - x0, y1 - y0);
    if largura < 1.0 || altura < 1.0 {
        return None;
    }
    Some(RetanguloPx {
        x: x0 as u32,
        y: y0 as u32,
        largura: largura as u32,
        altura: altura as u32,
    })
}

/// Quantos pixels da imagem cabem em 1 px lógico, por eixo.
pub fn escala_do_quadro(largura_img: u32, altura_img: u32, geometria: &Retangulo) -> (f64, f64) {
    if geometria.largura <= 0.0 || geometria.altura <= 0.0 {
        return (1.0, 1.0);
    }
    (
        f64::from(largura_img) / geometria.largura,
        f64::from(altura_img) / geometria.altura,
    )
}

/// Onde fica um monitor dentro de uma imagem única que cobre `uniao` (o que o portal devolve).
pub fn monitor_na_imagem(
    monitor: &Retangulo,
    uniao: &Retangulo,
    largura_img: u32,
    altura_img: u32,
) -> Option<RetanguloPx> {
    let (sx, sy) = escala_do_quadro(largura_img, altura_img, uniao);
    let relativo = Retangulo::novo(
        monitor.x - uniao.x,
        monitor.y - uniao.y,
        monitor.largura,
        monitor.altura,
    );
    para_pixels(&relativo, sx, sy, largura_img, altura_img)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Alca {
    NO,
    N,
    NE,
    L,
    SE,
    S,
    SO,
    O,
}

impl Alca {
    pub const CANTOS: [Alca; 4] = [Alca::NO, Alca::NE, Alca::SE, Alca::SO];
    pub const LADOS: [Alca; 4] = [Alca::N, Alca::L, Alca::S, Alca::O];
    pub const TODAS: [Alca; 8] = [
        Alca::NO,
        Alca::N,
        Alca::NE,
        Alca::L,
        Alca::SE,
        Alca::S,
        Alca::SO,
        Alca::O,
    ];

    /// Onde a alça fica num retângulo.
    pub fn posicao(self, r: &Retangulo) -> Ponto {
        let meio_x = r.x + r.largura / 2.0;
        let meio_y = r.y + r.altura / 2.0;
        match self {
            Alca::NO => Ponto::novo(r.x, r.y),
            Alca::N => Ponto::novo(meio_x, r.y),
            Alca::NE => Ponto::novo(r.direita(), r.y),
            Alca::L => Ponto::novo(r.direita(), meio_y),
            Alca::SE => Ponto::novo(r.direita(), r.baixo()),
            Alca::S => Ponto::novo(meio_x, r.baixo()),
            Alca::SO => Ponto::novo(r.x, r.baixo()),
            Alca::O => Ponto::novo(r.x, meio_y),
        }
    }

    /// Nome do cursor (CSS) que combina com a alça.
    pub fn cursor(self) -> &'static str {
        match self {
            Alca::NO | Alca::SE => "nwse-resize",
            Alca::NE | Alca::SO => "nesw-resize",
            Alca::N | Alca::S => "ns-resize",
            Alca::L | Alca::O => "ew-resize",
        }
    }

    fn mexe_oeste(self) -> bool {
        matches!(self, Alca::NO | Alca::O | Alca::SO)
    }

    fn mexe_leste(self) -> bool {
        matches!(self, Alca::NE | Alca::L | Alca::SE)
    }

    fn mexe_norte(self) -> bool {
        matches!(self, Alca::NO | Alca::N | Alca::NE)
    }

    fn mexe_sul(self) -> bool {
        matches!(self, Alca::SO | Alca::S | Alca::SE)
    }
}

/// A alça sob `p`, se houver. Os cantos vêm antes dos lados quando elas se sobrepõem (seleção pequena).
pub fn alca_em(r: &Retangulo, p: Ponto, raio: f64) -> Option<Alca> {
    Alca::CANTOS
        .iter()
        .chain(Alca::LADOS.iter())
        .copied()
        .find(|alca| {
            let centro = alca.posicao(r);
            (p.x - centro.x).abs() <= raio && (p.y - centro.y).abs() <= raio
        })
}

/// O retângulo depois de arrastar a alça até `p`. Passar do lado oposto vira o retângulo ao contrário,
/// como em qualquer editor.
pub fn redimensionar(inicial: &Retangulo, alca: Alca, p: Ponto, limite: &Retangulo) -> Retangulo {
    let p = limite.limitar_ponto(p);
    let (mut x0, mut y0, mut x1, mut y1) =
        (inicial.x, inicial.y, inicial.direita(), inicial.baixo());
    if alca.mexe_oeste() {
        x0 = p.x;
    }
    if alca.mexe_leste() {
        x1 = p.x;
    }
    if alca.mexe_norte() {
        y0 = p.y;
    }
    if alca.mexe_sul() {
        y1 = p.y;
    }
    Retangulo::de_pontos(Ponto::novo(x0, y0), Ponto::novo(x1, y1))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesto {
    Nenhum,
    Criando { origem: Ponto },
    Movendo { origem: Ponto, inicial: Retangulo },
    Redimensionando { alca: Alca, inicial: Retangulo },
}

/// O que um clique começou a fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inicio {
    Criando,
    Movendo,
    Redimensionando,
}

/// A área escolhida num monitor e o gesto do mouse que a está mudando.
#[derive(Debug, Clone)]
pub struct Selecao {
    rect: Option<Retangulo>,
    limite: Retangulo,
    gesto: Gesto,
}

impl Selecao {
    pub fn nova(limite: Retangulo) -> Self {
        Self {
            rect: None,
            limite,
            gesto: Gesto::Nenhum,
        }
    }

    pub fn retangulo(&self) -> Option<Retangulo> {
        self.rect
    }

    /// Define a área de uma vez (modo de teste e Ctrl+A).
    pub fn definir(&mut self, r: Retangulo) {
        let dentro = r.interseccao(&self.limite);
        self.rect = (!dentro.menor_que(1.0)).then_some(dentro);
        self.gesto = Gesto::Nenhum;
    }

    pub fn selecionar_tudo(&mut self) {
        self.definir(self.limite);
    }

    pub fn limpar(&mut self) {
        self.rect = None;
        self.gesto = Gesto::Nenhum;
    }

    /// Botão apertado em `p`: pega uma alça, move a área ou começa uma nova.
    pub fn pressionar(&mut self, p: Ponto) -> Inicio {
        if let Some(r) = self.rect {
            if let Some(alca) = alca_em(&r, p, RAIO_ALCA) {
                self.gesto = Gesto::Redimensionando { alca, inicial: r };
                return Inicio::Redimensionando;
            }
            if r.contem(p) {
                self.gesto = Gesto::Movendo {
                    origem: p,
                    inicial: r,
                };
                return Inicio::Movendo;
            }
        }
        self.rect = None;
        self.gesto = Gesto::Criando {
            origem: self.limite.limitar_ponto(p),
        };
        Inicio::Criando
    }

    pub fn arrastar(&mut self, p: Ponto) {
        match self.gesto {
            Gesto::Nenhum => {}
            Gesto::Criando { origem } => {
                let fim = self.limite.limitar_ponto(p);
                self.rect = Some(Retangulo::de_pontos(origem, fim));
            }
            Gesto::Movendo { origem, inicial } => {
                self.rect =
                    Some(inicial.deslocado_dentro(p.x - origem.x, p.y - origem.y, &self.limite));
            }
            Gesto::Redimensionando { alca, inicial } => {
                self.rect = Some(redimensionar(&inicial, alca, p, &self.limite));
            }
        }
    }

    /// Botão solto em `p`. Um arrasto minúsculo ao criar vira "nada selecionado"; ao redimensionar, a área
    /// volta como estava, para o usuário não perder a seleção sem querer.
    pub fn soltar(&mut self, p: Ponto) {
        self.arrastar(p);
        match self.gesto {
            Gesto::Criando { .. } => {
                if self.rect.is_some_and(|r| r.menor_que(MINIMO)) {
                    self.rect = None;
                }
            }
            Gesto::Redimensionando { inicial, .. } => {
                if self.rect.is_some_and(|r| r.menor_que(MINIMO)) {
                    self.rect = Some(inicial);
                }
            }
            Gesto::Movendo { .. } | Gesto::Nenhum => {}
        }
        self.gesto = Gesto::Nenhum;
    }

    /// O cursor que combina com o que o clique faria em `p` (ou com o gesto em andamento).
    pub fn cursor(&self, p: Ponto) -> &'static str {
        match self.gesto {
            Gesto::Criando { .. } => "crosshair",
            Gesto::Movendo { .. } => "move",
            Gesto::Redimensionando { alca, .. } => alca.cursor(),
            Gesto::Nenhum => match self.rect {
                Some(r) => match alca_em(&r, p, RAIO_ALCA) {
                    Some(alca) => alca.cursor(),
                    None if r.contem(p) => "move",
                    None => "crosshair",
                },
                None => "crosshair",
            },
        }
    }

    /// Setas do teclado: anda com a área, sem sair da tela.
    pub fn mover_por(&mut self, dx: f64, dy: f64) {
        if let Some(r) = self.rect {
            self.rect = Some(r.deslocado_dentro(dx, dy, &self.limite));
        }
    }

    /// Shift + setas: mexe nas bordas direita e de baixo (largura e altura), de 1 px para cima.
    pub fn redimensionar_por(&mut self, dx: f64, dy: f64) {
        if let Some(r) = self.rect {
            let largura = (r.largura + dx).clamp(1.0, (self.limite.direita() - r.x).max(1.0));
            let altura = (r.altura + dy).clamp(1.0, (self.limite.baixo() - r.y).max(1.0));
            self.rect = Some(Retangulo {
                largura,
                altura,
                ..r
            });
        }
    }
}

/// Onde pôr a barra de ferramentas (comprida, em pé): à direita da seleção, no topo; se não couber,
/// à esquerda; se também não, por dentro da borda direita.
pub fn posicionar_barra_lateral(sel: &Retangulo, barra: (f64, f64), limite: &Retangulo) -> Ponto {
    let (largura, altura) = barra;
    let a_direita = sel.direita() + MARGEM_BARRA;
    let a_esquerda = sel.x - MARGEM_BARRA - largura;
    let x = if a_direita + largura <= limite.direita() {
        a_direita
    } else if a_esquerda >= limite.x {
        a_esquerda
    } else {
        (sel.direita() - largura - MARGEM_BARRA).max(limite.x)
    };
    let y = sel.y.min(limite.baixo() - altura).max(limite.y);
    Ponto::novo(x, y)
}

/// Onde pôr a barra de ações (deitada): embaixo da seleção, alinhada à borda direita; se não couber,
/// em cima; se também não, por dentro da borda de baixo.
pub fn posicionar_barra_de_acoes(sel: &Retangulo, barra: (f64, f64), limite: &Retangulo) -> Ponto {
    let (largura, altura) = barra;
    let abaixo = sel.baixo() + MARGEM_BARRA;
    let acima = sel.y - MARGEM_BARRA - altura;
    let y = if abaixo + altura <= limite.baixo() {
        abaixo
    } else if acima >= limite.y {
        acima
    } else {
        (sel.baixo() - altura - MARGEM_BARRA).max(limite.y)
    };
    let x = (sel.direita() - largura).clamp(limite.x, (limite.direita() - largura).max(limite.x));
    Ponto::novo(x, y)
}

/// Se `barra` cai em cima de `fixa` (seleção pequena, duas barras), empurra `barra` para a esquerda,
/// depois para baixo e por fim para cima da outra, o que couber primeiro na tela.
pub fn desviar(barra: Retangulo, fixa: &Retangulo, limite: &Retangulo) -> Retangulo {
    if !barra.cruza(fixa) {
        return barra;
    }
    let esquerda = Retangulo {
        x: fixa.x - MARGEM_BARRA - barra.largura,
        ..barra
    };
    if esquerda.x >= limite.x {
        return esquerda;
    }
    let abaixo = Retangulo {
        y: fixa.baixo() + MARGEM_BARRA,
        ..barra
    };
    if abaixo.baixo() <= limite.baixo() {
        return abaixo;
    }
    let acima = Retangulo {
        y: fixa.y - MARGEM_BARRA - barra.altura,
        ..barra
    };
    if acima.y >= limite.y {
        return acima;
    }
    barra
}

/// Onde pôr a etiqueta de tamanho: logo acima do canto de cima à esquerda; sem espaço, por dentro.
pub fn posicionar_etiqueta(sel: &Retangulo, etiqueta: (f64, f64), limite: &Retangulo) -> Ponto {
    let (largura, altura) = etiqueta;
    let acima = sel.y - altura - 6.0;
    let y = if acima >= limite.y {
        acima
    } else {
        sel.y + 6.0
    };
    let x = sel
        .x
        .clamp(limite.x, (limite.direita() - largura).max(limite.x));
    Ponto::novo(x, y)
}

/// Onde pôr o painel da IA (largo, com texto). A ordem de preferência: colado a uma das barras (embaixo da de
/// ações, de preferência, com a borda direita alinhada à dela), depois colado à seleção e por fim ao lado das
/// barras; vale o primeiro lugar em que o painel caiba inteiro na tela sem cobrir a seleção nem as barras
/// (`ocupados`). Se a seleção ocupa quase a tela toda, o painel vai por dentro dela, no canto de baixo, saindo
/// do caminho das barras: ele nunca fica fora da tela.
pub fn posicionar_painel(
    sel: &Retangulo,
    painel: (f64, f64),
    ocupados: &[Retangulo],
    limite: &Retangulo,
) -> Retangulo {
    let (largura, altura) = painel;
    let x_maximo = (limite.direita() - largura).max(limite.x);
    let y_maximo = (limite.baixo() - altura).max(limite.y);
    // Puxa para dentro da tela; se isso o empurra para cima de algo, o candidato é descartado abaixo.
    let em = |x: f64, y: f64| {
        Retangulo::novo(
            x.clamp(limite.x, x_maximo),
            y.clamp(limite.y, y_maximo),
            largura,
            altura,
        )
    };
    let livre = |r: &Retangulo| !r.cruza(sel) && !ocupados.iter().any(|o| r.cruza(o));

    // Empilhado: embaixo e em cima de cada coisa, com a borda direita alinhada à dela.
    let empilhados = ocupados.iter().chain([sel]).flat_map(|o| {
        let x = o.direita() - largura;
        [
            em(x, o.baixo() + MARGEM_BARRA),
            em(x, o.y - MARGEM_BARRA - altura),
        ]
    });
    // Lado a lado: à direita e à esquerda de cada coisa, com o topo alinhado ao dela.
    let lado_a_lado = ocupados.iter().chain([sel]).flat_map(|o| {
        [
            em(o.direita() + MARGEM_BARRA, o.y),
            em(o.x - MARGEM_BARRA - largura, o.y),
        ]
    });
    // As barras vêm antes da seleção, e a de ações antes das outras (é a ordem de `ocupados`).
    let mut candidatos: Vec<Retangulo> = empilhados.chain(lado_a_lado).collect();
    // O painel tem de caber na tela de fato (só deixa de caber quando a tela é menor que ele).
    candidatos.retain(|c| {
        c.x >= limite.x
            && c.y >= limite.y
            && c.direita() <= limite.direita()
            && c.baixo() <= limite.baixo()
    });
    if let Some(achado) = candidatos.into_iter().find(livre) {
        return achado;
    }

    // Por dentro: no canto de baixo à direita da seleção, saindo do caminho das barras.
    let mut dentro = em(
        sel.direita() - largura - MARGEM_BARRA,
        sel.baixo() - altura - MARGEM_BARRA,
    );
    for o in ocupados {
        let desviado = desviar(dentro, o, limite);
        dentro = em(desviado.x, desviado.y);
    }
    dentro
}

/// Onde ficam a etiqueta de tamanho e as barras em volta de uma seleção.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disposicao {
    pub etiqueta: Retangulo,
    pub acoes: Retangulo,
    pub ferramentas: Option<Retangulo>,
}

/// Dispõe tudo de uma vez, com a barra de ações desviando da de ferramentas quando a seleção é pequena.
/// Cada tamanho é `(largura, altura)` em pixels lógicos.
pub fn dispor(
    sel: &Retangulo,
    etiqueta: (f64, f64),
    acoes: (f64, f64),
    ferramentas: Option<(f64, f64)>,
    limite: &Retangulo,
) -> Disposicao {
    let pe = posicionar_etiqueta(sel, etiqueta, limite);
    let ferramentas = ferramentas.map(|t| {
        let p = posicionar_barra_lateral(sel, t, limite);
        Retangulo::novo(p.x, p.y, t.0, t.1)
    });
    let pa = posicionar_barra_de_acoes(sel, acoes, limite);
    let mut barra_acoes = Retangulo::novo(pa.x, pa.y, acoes.0, acoes.1);
    if let Some(lateral) = &ferramentas {
        barra_acoes = desviar(barra_acoes, lateral, limite);
    }
    Disposicao {
        etiqueta: Retangulo::novo(pe.x, pe.y, etiqueta.0, etiqueta.1),
        acoes: barra_acoes,
        ferramentas,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const TELA: Retangulo = Retangulo::novo(0.0, 0.0, 1000.0, 600.0);

    fn p(x: f64, y: f64) -> Ponto {
        Ponto::novo(x, y)
    }

    #[test]
    fn retangulo_de_pontos_aceita_qualquer_direcao() {
        let r = Retangulo::de_pontos(p(50.0, 80.0), p(10.0, 20.0));
        assert_eq!(r, Retangulo::novo(10.0, 20.0, 40.0, 60.0));
        assert_eq!(r.direita(), 50.0);
        assert_eq!(r.baixo(), 80.0);
    }

    #[test]
    fn contem_inclui_as_bordas_e_cruza_nao() {
        let r = Retangulo::novo(10.0, 10.0, 20.0, 20.0);
        assert!(r.contem(p(10.0, 10.0)));
        assert!(r.contem(p(30.0, 30.0)));
        assert!(!r.contem(p(30.1, 20.0)));
        let colado = Retangulo::novo(30.0, 10.0, 5.0, 5.0);
        assert!(!r.cruza(&colado), "encostar na borda não é sobrepor");
        assert!(r.cruza(&Retangulo::novo(29.0, 29.0, 5.0, 5.0)));
    }

    #[test]
    fn interseccao_sem_encontro_fica_vazia() {
        let a = Retangulo::novo(0.0, 0.0, 10.0, 10.0);
        let b = Retangulo::novo(20.0, 20.0, 5.0, 5.0);
        let i = a.interseccao(&b);
        assert_eq!((i.largura, i.altura), (0.0, 0.0));
        let c = Retangulo::novo(5.0, 5.0, 10.0, 10.0);
        assert_eq!(a.interseccao(&c), Retangulo::novo(5.0, 5.0, 5.0, 5.0));
    }

    #[test]
    fn deslocar_nao_sai_da_tela_e_mantem_o_tamanho() {
        let r = Retangulo::novo(900.0, 500.0, 80.0, 60.0);
        let movido = r.deslocado_dentro(500.0, 500.0, &TELA);
        assert_eq!(movido, Retangulo::novo(920.0, 540.0, 80.0, 60.0));
        let voltou = r.deslocado_dentro(-5000.0, -5000.0, &TELA);
        assert_eq!(voltou, Retangulo::novo(0.0, 0.0, 80.0, 60.0));
    }

    #[test]
    fn deslocar_area_maior_que_o_limite_nao_estoura() {
        let grande = Retangulo::novo(0.0, 0.0, 2000.0, 1200.0);
        let movido = grande.deslocado_dentro(30.0, 30.0, &TELA);
        assert_eq!((movido.x, movido.y), (0.0, 0.0));
    }

    #[test]
    fn uniao_cobre_monitores_lado_a_lado_e_com_deslocamento() {
        let a = Retangulo::novo(0.0, 0.0, 1920.0, 1080.0);
        let b = Retangulo::novo(1920.0, 200.0, 1280.0, 720.0);
        assert_eq!(uniao_de(&[a, b]), Retangulo::novo(0.0, 0.0, 3200.0, 1080.0));
        let c = Retangulo::novo(-1280.0, 0.0, 1280.0, 1024.0);
        assert_eq!(
            uniao_de(&[a, c]),
            Retangulo::novo(-1280.0, 0.0, 3200.0, 1080.0)
        );
        assert_eq!(uniao_de(&[]), Retangulo::default());
    }

    #[test]
    fn pixels_acompanham_a_escala_e_arredondam_as_bordas() {
        let sel = Retangulo::novo(10.0, 10.0, 100.0, 50.0);
        let px = para_pixels(&sel, 2.0, 2.0, 3840, 2160).unwrap();
        assert_eq!(
            px,
            RetanguloPx {
                x: 20,
                y: 20,
                largura: 200,
                altura: 100
            }
        );

        // Escala 1,5: duas áreas vizinhas de 1 px lógico se encaixam sem buraco nem sobra, porque o que
        // se arredonda são as bordas (0,6 → 1, 2,1 → 2, 3,6 → 4) e não "origem + tamanho arredondado".
        let a = para_pixels(&Retangulo::novo(0.4, 0.0, 1.0, 10.0), 1.5, 1.5, 100, 100).unwrap();
        let b = para_pixels(&Retangulo::novo(1.4, 0.0, 1.0, 10.0), 1.5, 1.5, 100, 100).unwrap();
        assert_eq!((a.x, a.largura), (1, 1));
        assert_eq!((b.x, b.largura), (2, 2));
        assert_eq!(a.x + a.largura, b.x);
    }

    #[test]
    fn pixels_cortam_no_limite_da_imagem_e_rejeitam_area_vazia() {
        let sel = Retangulo::novo(900.0, 500.0, 500.0, 500.0);
        let px = para_pixels(&sel, 1.0, 1.0, 1000, 600).unwrap();
        assert_eq!((px.largura, px.altura), (100, 100));
        let fora = Retangulo::novo(2000.0, 0.0, 10.0, 10.0);
        assert_eq!(para_pixels(&fora, 1.0, 1.0, 1000, 600), None);
        let fina = Retangulo::novo(0.0, 0.0, 0.2, 100.0);
        assert_eq!(para_pixels(&fina, 1.0, 1.0, 1000, 600), None);
    }

    #[test]
    fn escala_do_quadro_sai_da_razao_entre_imagem_e_tela() {
        let tela = Retangulo::novo(0.0, 0.0, 1536.0, 864.0);
        let (sx, sy) = escala_do_quadro(1920, 1080, &tela);
        assert!((sx - 1.25).abs() < 1e-9 && (sy - 1.25).abs() < 1e-9);
        assert_eq!(
            escala_do_quadro(100, 100, &Retangulo::default()),
            (1.0, 1.0)
        );
    }

    #[test]
    fn monitor_na_imagem_recorta_cada_tela_da_imagem_unica() {
        let esq = Retangulo::novo(0.0, 0.0, 1920.0, 1080.0);
        let dir = Retangulo::novo(1920.0, 0.0, 1280.0, 1024.0);
        let uniao = uniao_de(&[esq, dir]);
        // A imagem do portal em escala 1: 3200x1080.
        let a = monitor_na_imagem(&esq, &uniao, 3200, 1080).unwrap();
        let b = monitor_na_imagem(&dir, &uniao, 3200, 1080).unwrap();
        assert_eq!((a.x, a.y, a.largura, a.altura), (0, 0, 1920, 1080));
        assert_eq!((b.x, b.y, b.largura, b.altura), (1920, 0, 1280, 1024));
        // Em escala 2 tudo dobra.
        let b2 = monitor_na_imagem(&dir, &uniao, 6400, 2160).unwrap();
        assert_eq!((b2.x, b2.largura, b2.altura), (3840, 2560, 2048));
    }

    #[test]
    fn alca_em_prefere_cantos_e_respeita_o_raio() {
        let r = Retangulo::novo(100.0, 100.0, 200.0, 100.0);
        assert_eq!(alca_em(&r, p(100.0, 100.0), RAIO_ALCA), Some(Alca::NO));
        assert_eq!(alca_em(&r, p(104.0, 96.0), RAIO_ALCA), Some(Alca::NO));
        assert_eq!(alca_em(&r, p(300.0, 150.0), RAIO_ALCA), Some(Alca::L));
        assert_eq!(alca_em(&r, p(200.0, 200.0), RAIO_ALCA), Some(Alca::S));
        assert_eq!(alca_em(&r, p(200.0, 150.0), RAIO_ALCA), None);
        assert_eq!(alca_em(&r, p(120.0, 100.0), RAIO_ALCA), None);

        // Seleção minúscula: a alça do canto ganha da do lado.
        let pequena = Retangulo::novo(100.0, 100.0, 10.0, 10.0);
        assert_eq!(
            alca_em(&pequena, p(105.0, 100.0), RAIO_ALCA),
            Some(Alca::NO)
        );
    }

    #[test]
    fn cursor_de_cada_alca_aponta_para_o_lado_certo() {
        assert_eq!(Alca::NO.cursor(), "nwse-resize");
        assert_eq!(Alca::SE.cursor(), "nwse-resize");
        assert_eq!(Alca::NE.cursor(), "nesw-resize");
        assert_eq!(Alca::SO.cursor(), "nesw-resize");
        assert_eq!(Alca::N.cursor(), "ns-resize");
        assert_eq!(Alca::O.cursor(), "ew-resize");
    }

    #[test]
    fn redimensionar_mexe_so_nas_bordas_da_alca() {
        let r = Retangulo::novo(100.0, 100.0, 200.0, 100.0);
        let l = redimensionar(&r, Alca::L, p(400.0, 500.0), &TELA);
        assert_eq!(l, Retangulo::novo(100.0, 100.0, 300.0, 100.0));
        let n = redimensionar(&r, Alca::N, p(0.0, 50.0), &TELA);
        assert_eq!(n, Retangulo::novo(100.0, 50.0, 200.0, 150.0));
        let se = redimensionar(&r, Alca::SE, p(350.0, 260.0), &TELA);
        assert_eq!(se, Retangulo::novo(100.0, 100.0, 250.0, 160.0));
        let no = redimensionar(&r, Alca::NO, p(80.0, 90.0), &TELA);
        assert_eq!(no, Retangulo::novo(80.0, 90.0, 220.0, 110.0));
    }

    #[test]
    fn redimensionar_passando_do_outro_lado_vira_o_retangulo() {
        let r = Retangulo::novo(100.0, 100.0, 200.0, 100.0);
        let virou = redimensionar(&r, Alca::L, p(40.0, 150.0), &TELA);
        assert_eq!(virou, Retangulo::novo(40.0, 100.0, 60.0, 100.0));
        let virou = redimensionar(&r, Alca::SO, p(350.0, 40.0), &TELA);
        assert_eq!(virou, Retangulo::novo(300.0, 40.0, 50.0, 60.0));
    }

    #[test]
    fn redimensionar_nao_passa_da_tela() {
        let r = Retangulo::novo(100.0, 100.0, 200.0, 100.0);
        let fora = redimensionar(&r, Alca::SE, p(5000.0, 5000.0), &TELA);
        assert_eq!(fora, Retangulo::novo(100.0, 100.0, 900.0, 500.0));
    }

    #[test]
    fn arrastar_cria_a_selecao_em_qualquer_direcao() {
        let mut s = Selecao::nova(TELA);
        assert_eq!(s.pressionar(p(300.0, 200.0)), Inicio::Criando);
        s.arrastar(p(100.0, 50.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(100.0, 50.0, 200.0, 150.0))
        );
        s.soltar(p(100.0, 50.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(100.0, 50.0, 200.0, 150.0))
        );
    }

    #[test]
    fn arrastar_para_fora_da_tela_para_na_borda() {
        let mut s = Selecao::nova(TELA);
        s.pressionar(p(900.0, 500.0));
        s.soltar(p(1500.0, 900.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(900.0, 500.0, 100.0, 100.0))
        );
    }

    #[test]
    fn clique_sem_arrastar_nao_deixa_selecao() {
        let mut s = Selecao::nova(TELA);
        s.pressionar(p(300.0, 200.0));
        s.soltar(p(301.0, 201.0));
        assert_eq!(s.retangulo(), None);
    }

    #[test]
    fn clicar_fora_comeca_outra_selecao_e_dentro_move() {
        let mut s = Selecao::nova(TELA);
        s.definir(Retangulo::novo(100.0, 100.0, 200.0, 100.0));

        assert_eq!(s.pressionar(p(200.0, 150.0)), Inicio::Movendo);
        s.soltar(p(250.0, 190.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(150.0, 140.0, 200.0, 100.0))
        );

        assert_eq!(s.pressionar(p(700.0, 400.0)), Inicio::Criando);
        s.arrastar(p(800.0, 450.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(700.0, 400.0, 100.0, 50.0))
        );
    }

    #[test]
    fn pegar_a_alca_redimensiona_e_soltar_pequeno_demais_desfaz() {
        let mut s = Selecao::nova(TELA);
        s.definir(Retangulo::novo(100.0, 100.0, 200.0, 100.0));
        assert_eq!(s.pressionar(p(300.0, 200.0)), Inicio::Redimensionando);
        s.arrastar(p(350.0, 260.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(100.0, 100.0, 250.0, 160.0))
        );
        s.soltar(p(101.0, 101.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(100.0, 100.0, 200.0, 100.0)),
            "encolher até sumir volta ao que era"
        );
    }

    #[test]
    fn mover_a_selecao_para_na_borda_da_tela() {
        let mut s = Selecao::nova(TELA);
        s.definir(Retangulo::novo(100.0, 100.0, 200.0, 100.0));
        s.pressionar(p(200.0, 150.0));
        s.soltar(p(5000.0, -5000.0));
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(800.0, 0.0, 200.0, 100.0))
        );
    }

    #[test]
    fn cursor_muda_conforme_o_que_esta_sob_o_mouse() {
        let mut s = Selecao::nova(TELA);
        assert_eq!(s.cursor(p(10.0, 10.0)), "crosshair");
        s.definir(Retangulo::novo(100.0, 100.0, 200.0, 100.0));
        assert_eq!(s.cursor(p(200.0, 150.0)), "move");
        assert_eq!(s.cursor(p(100.0, 100.0)), "nwse-resize");
        assert_eq!(s.cursor(p(300.0, 150.0)), "ew-resize");
        assert_eq!(s.cursor(p(600.0, 400.0)), "crosshair");
        s.pressionar(p(300.0, 150.0));
        assert_eq!(
            s.cursor(p(0.0, 0.0)),
            "ew-resize",
            "durante o gesto manda o gesto"
        );
    }

    #[test]
    fn selecionar_tudo_e_limpar() {
        let mut s = Selecao::nova(TELA);
        s.selecionar_tudo();
        assert_eq!(s.retangulo(), Some(TELA));
        s.limpar();
        assert_eq!(s.retangulo(), None);
    }

    #[test]
    fn setas_movem_e_shift_setas_redimensionam() {
        let mut s = Selecao::nova(TELA);
        s.definir(Retangulo::novo(100.0, 100.0, 200.0, 100.0));
        s.mover_por(1.0, -1.0);
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(101.0, 99.0, 200.0, 100.0))
        );
        s.redimensionar_por(10.0, 5.0);
        assert_eq!(
            s.retangulo(),
            Some(Retangulo::novo(101.0, 99.0, 210.0, 105.0))
        );
        s.redimensionar_por(-1000.0, -1000.0);
        assert_eq!(s.retangulo(), Some(Retangulo::novo(101.0, 99.0, 1.0, 1.0)));
        s.mover_por(-1000.0, -1000.0);
        assert_eq!(s.retangulo().map(|r| (r.x, r.y)), Some((0.0, 0.0)));
    }

    #[test]
    fn definir_ignora_area_fora_da_tela() {
        let mut s = Selecao::nova(TELA);
        s.definir(Retangulo::novo(5000.0, 5000.0, 100.0, 100.0));
        assert_eq!(s.retangulo(), None);
    }

    #[test]
    fn barra_lateral_vai_para_a_direita_e_depois_para_a_esquerda() {
        let barra = (40.0, 300.0);
        let sel = Retangulo::novo(100.0, 50.0, 200.0, 200.0);
        let pos = posicionar_barra_lateral(&sel, barra, &TELA);
        assert_eq!((pos.x, pos.y), (308.0, 50.0));

        let encostada = Retangulo::novo(760.0, 50.0, 230.0, 200.0);
        let pos = posicionar_barra_lateral(&encostada, barra, &TELA);
        assert_eq!(
            pos.x,
            760.0 - 8.0 - 40.0,
            "sem espaço à direita, vai para a esquerda"
        );

        let tela_toda = Retangulo::novo(0.0, 0.0, 1000.0, 600.0);
        let pos = posicionar_barra_lateral(&tela_toda, barra, &TELA);
        assert_eq!(
            pos.x,
            1000.0 - 40.0 - 8.0,
            "sem espaço nenhum, fica por dentro"
        );
    }

    #[test]
    fn barra_lateral_nao_passa_da_borda_de_baixo() {
        let sel = Retangulo::novo(100.0, 500.0, 200.0, 90.0);
        let pos = posicionar_barra_lateral(&sel, (40.0, 300.0), &TELA);
        assert_eq!(pos.y, 300.0, "sobe o que for preciso para caber");
    }

    #[test]
    fn barra_de_acoes_fica_embaixo_alinhada_a_direita() {
        let sel = Retangulo::novo(100.0, 50.0, 400.0, 200.0);
        let pos = posicionar_barra_de_acoes(&sel, (240.0, 44.0), &TELA);
        assert_eq!((pos.x, pos.y), (500.0 - 240.0, 258.0));
    }

    #[test]
    fn barra_de_acoes_sobe_quando_nao_cabe_embaixo() {
        let sel = Retangulo::novo(100.0, 400.0, 400.0, 195.0);
        let pos = posicionar_barra_de_acoes(&sel, (240.0, 44.0), &TELA);
        assert_eq!(pos.y, 400.0 - 8.0 - 44.0);
        let toda = Retangulo::novo(0.0, 0.0, 1000.0, 600.0);
        let pos = posicionar_barra_de_acoes(&toda, (240.0, 44.0), &TELA);
        assert_eq!(pos.y, 600.0 - 44.0 - 8.0, "sem espaço nenhum, por dentro");
    }

    #[test]
    fn barra_de_acoes_estreita_nao_sai_pela_esquerda() {
        let sel = Retangulo::novo(10.0, 50.0, 60.0, 60.0);
        let pos = posicionar_barra_de_acoes(&sel, (240.0, 44.0), &TELA);
        assert_eq!(pos.x, 0.0);
    }

    #[test]
    fn desviar_empurra_a_barra_para_fora_da_outra() {
        let lateral = Retangulo::novo(308.0, 50.0, 40.0, 300.0);
        let acoes = Retangulo::novo(260.0, 330.0, 240.0, 44.0);
        let depois = desviar(acoes, &lateral, &TELA);
        assert!(!depois.cruza(&lateral), "{depois:?}");
        assert_eq!(depois.y, acoes.y, "primeiro tenta só andar para o lado");

        let livre = Retangulo::novo(0.0, 500.0, 100.0, 44.0);
        assert_eq!(desviar(livre, &lateral, &TELA), livre);
    }

    #[test]
    fn desviar_sem_espaco_a_esquerda_vai_para_baixo() {
        let lateral = Retangulo::novo(100.0, 50.0, 40.0, 300.0);
        let acoes = Retangulo::novo(60.0, 330.0, 240.0, 44.0);
        let depois = desviar(acoes, &lateral, &TELA);
        assert!(!depois.cruza(&lateral), "{depois:?}");
        assert_eq!(depois.y, 350.0 + 8.0);
    }

    #[test]
    fn dispor_sem_ferramentas_so_poe_etiqueta_e_acoes() {
        let sel = Retangulo::novo(100.0, 100.0, 400.0, 200.0);
        let d = dispor(&sel, (90.0, 24.0), (240.0, 44.0), None, &TELA);
        assert_eq!(d.ferramentas, None);
        assert_eq!((d.etiqueta.x, d.etiqueta.y), (100.0, 70.0));
        assert_eq!((d.acoes.x, d.acoes.y), (260.0, 308.0));
        assert_eq!((d.acoes.largura, d.acoes.altura), (240.0, 44.0));
    }

    #[test]
    fn dispor_com_as_duas_barras_nunca_as_sobrepoe() {
        // Seleção baixa: a barra lateral (alta) passa da borda de baixo e esbarraria na de ações.
        for sel in [
            Retangulo::novo(100.0, 100.0, 300.0, 60.0),
            Retangulo::novo(500.0, 400.0, 200.0, 40.0),
            Retangulo::novo(10.0, 10.0, 50.0, 50.0),
            Retangulo::novo(700.0, 100.0, 290.0, 90.0),
        ] {
            let d = dispor(
                &sel,
                (90.0, 24.0),
                (240.0, 44.0),
                Some((40.0, 330.0)),
                &TELA,
            );
            let lateral = d.ferramentas.unwrap();
            assert!(!d.acoes.cruza(&lateral), "{sel:?} → {d:?}");
        }
    }

    #[test]
    fn etiqueta_fica_acima_e_desce_para_dentro_no_topo_da_tela() {
        let sel = Retangulo::novo(100.0, 100.0, 200.0, 100.0);
        let pos = posicionar_etiqueta(&sel, (90.0, 24.0), &TELA);
        assert_eq!((pos.x, pos.y), (100.0, 100.0 - 24.0 - 6.0));
        let no_topo = Retangulo::novo(100.0, 0.0, 200.0, 100.0);
        let pos = posicionar_etiqueta(&no_topo, (90.0, 24.0), &TELA);
        assert_eq!(pos.y, 6.0);
        let na_ponta = Retangulo::novo(980.0, 100.0, 20.0, 100.0);
        let pos = posicionar_etiqueta(&na_ponta, (90.0, 24.0), &TELA);
        assert_eq!(pos.x, 910.0);
    }

    const PAINEL: (f64, f64) = (420.0, 200.0);

    /// A disposição normal das barras de uma seleção, como a sessão faz.
    fn barras(sel: &Retangulo) -> Vec<Retangulo> {
        let d = dispor(sel, (90.0, 24.0), (240.0, 44.0), Some((40.0, 330.0)), &TELA);
        vec![d.acoes, d.ferramentas.unwrap(), d.etiqueta]
    }

    fn painel_para(sel: &Retangulo) -> (Retangulo, Vec<Retangulo>) {
        let ocupados = barras(sel);
        (posicionar_painel(sel, PAINEL, &ocupados, &TELA), ocupados)
    }

    fn confere_que_e_valido(sel: &Retangulo) {
        let (painel, ocupados) = painel_para(sel);
        assert!(
            painel.x >= 0.0
                && painel.y >= 0.0
                && painel.direita() <= TELA.direita()
                && painel.baixo() <= TELA.baixo(),
            "{sel:?} → painel fora da tela: {painel:?}"
        );
        assert_eq!((painel.largura, painel.altura), PAINEL);
        for o in &ocupados {
            assert!(
                !painel.cruza(o),
                "{sel:?} → painel em cima de {o:?}: {painel:?}"
            );
        }
    }

    #[test]
    fn painel_fica_embaixo_da_barra_de_acoes_alinhado_a_direita() {
        let sel = Retangulo::novo(100.0, 50.0, 500.0, 150.0);
        let (painel, ocupados) = painel_para(&sel);
        let acoes = ocupados[0];
        assert_eq!(painel.direita(), acoes.direita());
        assert_eq!(painel.y, acoes.baixo() + MARGEM_BARRA);
        assert!(!painel.cruza(&sel));
    }

    #[test]
    fn painel_sobe_para_cima_da_barra_quando_a_selecao_esta_embaixo() {
        // A barra de ações vai para cima da seleção (não cabe embaixo) e o painel fica acima dela.
        let sel = Retangulo::novo(100.0, 400.0, 500.0, 190.0);
        let (painel, ocupados) = painel_para(&sel);
        let acoes = ocupados[0];
        assert!(acoes.baixo() <= sel.y, "a barra está acima da seleção");
        assert!(painel.baixo() <= acoes.y, "{painel:?} {acoes:?}");
        confere_que_e_valido(&sel);
    }

    #[test]
    fn painel_vai_para_o_lado_quando_nao_cabe_nem_acima_nem_abaixo() {
        // Seleção alta e estreita no meio da tela: sobra espaço dos lados.
        let sel = Retangulo::novo(300.0, 10.0, 160.0, 580.0);
        let (painel, _) = painel_para(&sel);
        assert!(!painel.cruza(&sel), "{painel:?}");
        confere_que_e_valido(&sel);
    }

    #[test]
    fn painel_com_a_selecao_na_tela_toda_vai_por_dentro_sem_cobrir_as_barras() {
        let sel = Retangulo::novo(0.0, 0.0, 1000.0, 600.0);
        let (painel, ocupados) = painel_para(&sel);
        assert!(sel.contem(Ponto::novo(painel.x, painel.y)));
        confere_que_e_valido(&sel);
        assert!(ocupados.iter().all(|o| !painel.cruza(o)));
    }

    #[test]
    fn painel_nunca_sai_da_tela_nem_cobre_barras_em_varias_selecoes() {
        let selecoes = [
            Retangulo::novo(100.0, 100.0, 300.0, 60.0),
            Retangulo::novo(500.0, 400.0, 200.0, 40.0),
            Retangulo::novo(10.0, 10.0, 50.0, 50.0),
            Retangulo::novo(700.0, 100.0, 290.0, 90.0),
            Retangulo::novo(0.0, 0.0, 1000.0, 300.0),
            Retangulo::novo(0.0, 300.0, 1000.0, 300.0),
            Retangulo::novo(200.0, 100.0, 600.0, 400.0),
            Retangulo::novo(900.0, 500.0, 100.0, 100.0),
        ];
        for sel in &selecoes {
            confere_que_e_valido(sel);
        }
    }

    #[test]
    fn painel_maior_que_a_tela_fica_no_canto_sem_estourar() {
        let pequena = Retangulo::novo(0.0, 0.0, 300.0, 200.0);
        let sel = Retangulo::novo(10.0, 10.0, 100.0, 100.0);
        let painel = posicionar_painel(&sel, (420.0, 260.0), &[], &pequena);
        assert_eq!((painel.x, painel.y), (0.0, 0.0));
    }

    #[test]
    fn painel_sem_barras_vai_embaixo_da_selecao() {
        let sel = Retangulo::novo(100.0, 50.0, 400.0, 100.0);
        let painel = posicionar_painel(&sel, PAINEL, &[], &TELA);
        assert_eq!(painel, Retangulo::novo(500.0 - 420.0, 158.0, 420.0, 200.0));
    }
}
