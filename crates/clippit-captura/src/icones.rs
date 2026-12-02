//! Ícones da interface: o mesmo conjunto Lucide do resto do Clippit (ISC, ver
//! `gnome-extension/clippit-corretor@clippit/icons/LICENSE-lucide.txt`), desenhados direto no cairo.
//!
//! Cada ícone é uma lista de formas num quadrado de 24x24, com traço de 2 e pontas redondas, o mesmo
//! desenho dos SVG da extensão. Assim a captura não precisa de librsvg nem de tema de ícones instalado,
//! e a cor vem de quem desenha (o `color` do CSS do botão).

use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "as ferramentas do editor e as ações de IA usam o restante"
    )
)]
pub enum Icone {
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
    Paleta,
    Desfazer,
    Refazer,
    Copiar,
    Salvar,
    Fechar,
    Confirmar,
    Ia,
    LerTexto,
    Esconder,
    Traduzir,
    Enviar,
}

#[derive(Debug, Clone, Copy)]
enum Forma {
    Caminho(&'static str),
    /// Circunferência: centro e raio.
    Circulo(f64, f64, f64),
    /// Círculo preenchido: centro e raio.
    Ponto(f64, f64, f64),
    /// Retângulo de cantos redondos: x, y, largura, altura, raio.
    Retangulo(f64, f64, f64, f64, f64),
}

impl Icone {
    fn formas(self) -> &'static [Forma] {
        use Forma::*;
        match self {
            Icone::Selecionar => &[Caminho(
                "M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z",
            )],
            Icone::Lapis => &[
                Caminho("M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"),
                Caminho("m15 5 4 4"),
            ],
            Icone::Linha => &[Caminho("M22 2 2 22")],
            Icone::Seta => &[Caminho("M7 7h10v10"), Caminho("M7 17 17 7")],
            Icone::Retangulo => &[Retangulo(3.0, 3.0, 18.0, 18.0, 2.0)],
            Icone::Elipse => &[Circulo(12.0, 12.0, 10.0)],
            Icone::Marcador => &[
                Caminho("m9 11-6 6v3h9l3-3"),
                Caminho("m22 12-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4"),
            ],
            Icone::Texto => &[
                Caminho("M12 4v16"),
                Caminho("M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2"),
                Caminho("M9 20h6"),
            ],
            Icone::Mosaico => &[
                Retangulo(3.0, 3.0, 18.0, 18.0, 2.0),
                Caminho("M3 9h18"),
                Caminho("M3 15h18"),
                Caminho("M9 3v18"),
                Caminho("M15 3v18"),
            ],
            Icone::Passos => &[Circulo(12.0, 12.0, 10.0), Caminho("M10 9.5 12.5 8v8")],
            Icone::Paleta => &[
                Ponto(13.5, 6.5, 0.5),
                Ponto(17.5, 10.5, 0.5),
                Ponto(8.5, 7.5, 0.5),
                Ponto(6.5, 12.5, 0.5),
                Caminho("M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"),
            ],
            Icone::Desfazer => &[
                Caminho("M9 14 4 9l5-5"),
                Caminho("M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"),
            ],
            Icone::Refazer => &[
                Caminho("m15 14 5-5-5-5"),
                Caminho("M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13"),
            ],
            Icone::Copiar => &[
                Retangulo(8.0, 8.0, 14.0, 14.0, 2.0),
                Caminho("M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"),
            ],
            Icone::Salvar => &[
                Caminho("M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"),
                Caminho("m7 10 5 5 5-5"),
                Caminho("M12 15V3"),
            ],
            Icone::Fechar => &[Caminho("M18 6 6 18"), Caminho("m6 6 12 12")],
            Icone::Confirmar => &[Caminho("M20 6 9 17l-5-5")],
            Icone::Ia => &[
                Caminho("M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"),
                Caminho("M20 3v4"),
                Caminho("M22 5h-4"),
                Caminho("M4 17v2"),
                Caminho("M5 18H3"),
            ],
            Icone::LerTexto => &[
                Caminho("M3 7V5a2 2 0 0 1 2-2h2"),
                Caminho("M17 3h2a2 2 0 0 1 2 2v2"),
                Caminho("M21 17v2a2 2 0 0 1-2 2h-2"),
                Caminho("M7 21H5a2 2 0 0 1-2-2v-2"),
                Caminho("M7 8h8"),
                Caminho("M7 12h10"),
                Caminho("M7 16h6"),
            ],
            Icone::Esconder => &[
                Caminho("M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49"),
                Caminho("M14.084 14.158a3 3 0 0 1-4.242-4.242"),
                Caminho("M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143"),
                Caminho("m2 2 20 20"),
            ],
            Icone::Traduzir => &[
                Caminho("m5 8 6 6"),
                Caminho("m4 14 6-6 2-3"),
                Caminho("M2 5h12"),
                Caminho("M7 2h1"),
                Caminho("m22 22-5-10-5 10"),
                Caminho("M14 18h6"),
            ],
            Icone::Enviar => &[Caminho("m5 12 7-7 7 7"), Caminho("M12 19V5")],
        }
    }

    /// Todos, para os testes e para conferir que nenhum ficou sem desenho.
    #[cfg(test)]
    pub const TODOS: [Icone; 22] = [
        Icone::Selecionar,
        Icone::Lapis,
        Icone::Linha,
        Icone::Seta,
        Icone::Retangulo,
        Icone::Elipse,
        Icone::Marcador,
        Icone::Texto,
        Icone::Mosaico,
        Icone::Passos,
        Icone::Paleta,
        Icone::Desfazer,
        Icone::Refazer,
        Icone::Copiar,
        Icone::Salvar,
        Icone::Fechar,
        Icone::Confirmar,
        Icone::Ia,
        Icone::LerTexto,
        Icone::Esconder,
        Icone::Traduzir,
        Icone::Enviar,
    ];
}

/// Um passo de um caminho SVG, já em coordenadas absolutas. Arcos e curvas quadráticas viram cúbicas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Mover(f64, f64),
    Linha(f64, f64),
    Curva(f64, f64, f64, f64, f64, f64),
    Fechar,
}

struct Leitor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Leitor<'a> {
    fn novo(texto: &'a str) -> Self {
        Self {
            bytes: texto.as_bytes(),
            pos: 0,
        }
    }

    fn pular_separadores(&mut self) {
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b',')
        {
            self.pos += 1;
        }
    }

    fn espiar(&mut self) -> Option<u8> {
        self.pular_separadores();
        self.bytes.get(self.pos).copied()
    }

    /// Lê um número como o SVG escreve: `.5.5` são dois números e `1-2` também.
    fn numero(&mut self) -> Option<f64> {
        self.pular_separadores();
        let inicio = self.pos;
        if matches!(self.bytes.get(self.pos), Some(b'-' | b'+')) {
            self.pos += 1;
        }
        let mut viu_ponto = false;
        while let Some(&c) = self.bytes.get(self.pos) {
            match c {
                b'0'..=b'9' => self.pos += 1,
                b'.' if !viu_ponto => {
                    viu_ponto = true;
                    self.pos += 1;
                }
                _ => break,
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            let mut fim = self.pos + 1;
            if matches!(self.bytes.get(fim), Some(b'-' | b'+')) {
                fim += 1;
            }
            if self.bytes.get(fim).is_some_and(u8::is_ascii_digit) {
                while self.bytes.get(fim).is_some_and(u8::is_ascii_digit) {
                    fim += 1;
                }
                self.pos = fim;
            }
        }
        std::str::from_utf8(&self.bytes[inicio..self.pos])
            .ok()?
            .parse()
            .ok()
    }

    /// As bandeiras de um arco são um dígito só e podem vir coladas no número seguinte.
    fn bandeira(&mut self) -> Option<bool> {
        match self.espiar()? {
            b'0' => {
                self.pos += 1;
                Some(false)
            }
            b'1' => {
                self.pos += 1;
                Some(true)
            }
            _ => None,
        }
    }

    fn par(&mut self) -> Option<(f64, f64)> {
        Some((self.numero()?, self.numero()?))
    }
}

/// Converte o atributo `d` de um `<path>` em segmentos absolutos. Se o texto estiver quebrado, devolve o
/// que conseguiu ler até ali (um ícone meio desenhado é melhor que nenhum).
pub fn analisar_caminho(d: &str) -> Vec<Seg> {
    analisar_completo(d).0
}

/// Como [`analisar_caminho`], e diz se leu o texto até o fim (para os testes pegarem ícone cortado).
fn analisar_completo(d: &str) -> (Vec<Seg>, bool) {
    let mut leitor = Leitor::novo(d);
    let mut segs = Vec::new();
    let (mut x, mut y) = (0.0_f64, 0.0_f64);
    let (mut inicio_x, mut inicio_y) = (0.0_f64, 0.0_f64);
    let mut ultimo_controle: Option<(f64, f64)> = None;
    let mut comando: Option<u8> = None;

    while let Some(c) = leitor.espiar() {
        if c.is_ascii_alphabetic() {
            leitor.pos += 1;
            comando = Some(c);
        } else if comando.is_none() {
            break;
        } else if comando == Some(b'M') {
            // Pares depois do primeiro `M` são `L`.
            comando = Some(b'L');
        } else if comando == Some(b'm') {
            comando = Some(b'l');
        } else if matches!(comando, Some(b'Z' | b'z')) {
            break;
        }
        let Some(cmd) = comando else { break };
        let relativo = cmd.is_ascii_lowercase();
        let (base_x, base_y) = if relativo { (x, y) } else { (0.0, 0.0) };
        let mut controle_novo = None;

        match cmd.to_ascii_uppercase() {
            b'M' => {
                let Some((px, py)) = leitor.par() else { break };
                (x, y) = (base_x + px, base_y + py);
                (inicio_x, inicio_y) = (x, y);
                segs.push(Seg::Mover(x, y));
            }
            b'L' => {
                let Some((px, py)) = leitor.par() else { break };
                (x, y) = (base_x + px, base_y + py);
                segs.push(Seg::Linha(x, y));
            }
            b'H' => {
                let Some(px) = leitor.numero() else { break };
                x = base_x + px;
                segs.push(Seg::Linha(x, y));
            }
            b'V' => {
                let Some(py) = leitor.numero() else { break };
                y = base_y + py;
                segs.push(Seg::Linha(x, y));
            }
            b'C' => {
                let (Some(a), Some(b), Some(f)) = (leitor.par(), leitor.par(), leitor.par()) else {
                    break;
                };
                let (c1x, c1y) = (base_x + a.0, base_y + a.1);
                let (c2x, c2y) = (base_x + b.0, base_y + b.1);
                let (fx, fy) = (base_x + f.0, base_y + f.1);
                segs.push(Seg::Curva(c1x, c1y, c2x, c2y, fx, fy));
                controle_novo = Some((c2x, c2y));
                (x, y) = (fx, fy);
            }
            b'S' => {
                let (Some(b), Some(f)) = (leitor.par(), leitor.par()) else {
                    break;
                };
                let (c1x, c1y) = match ultimo_controle {
                    Some((cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    None => (x, y),
                };
                let (c2x, c2y) = (base_x + b.0, base_y + b.1);
                let (fx, fy) = (base_x + f.0, base_y + f.1);
                segs.push(Seg::Curva(c1x, c1y, c2x, c2y, fx, fy));
                controle_novo = Some((c2x, c2y));
                (x, y) = (fx, fy);
            }
            b'Q' => {
                let (Some(q), Some(f)) = (leitor.par(), leitor.par()) else {
                    break;
                };
                let (qx, qy) = (base_x + q.0, base_y + q.1);
                let (fx, fy) = (base_x + f.0, base_y + f.1);
                segs.push(Seg::Curva(
                    x + 2.0 / 3.0 * (qx - x),
                    y + 2.0 / 3.0 * (qy - y),
                    fx + 2.0 / 3.0 * (qx - fx),
                    fy + 2.0 / 3.0 * (qy - fy),
                    fx,
                    fy,
                ));
                (x, y) = (fx, fy);
            }
            b'A' => {
                let (Some(r), Some(rot), Some(grande), Some(varre), Some(f)) = (
                    leitor.par(),
                    leitor.numero(),
                    leitor.bandeira(),
                    leitor.bandeira(),
                    leitor.par(),
                ) else {
                    break;
                };
                let (fx, fy) = (base_x + f.0, base_y + f.1);
                segs.extend(arco_para_curvas(x, y, r.0, r.1, rot, grande, varre, fx, fy));
                (x, y) = (fx, fy);
            }
            b'Z' => {
                segs.push(Seg::Fechar);
                (x, y) = (inicio_x, inicio_y);
            }
            _ => break,
        }
        ultimo_controle = controle_novo;
    }
    let completo = leitor.espiar().is_none();
    (segs, completo)
}

/// Arco elíptico do SVG (notas de implementação F.6.5) em curvas cúbicas, uma por quarto de volta.
#[allow(clippy::too_many_arguments)]
fn arco_para_curvas(
    x0: f64,
    y0: f64,
    rx: f64,
    ry: f64,
    graus: f64,
    grande: bool,
    varre: bool,
    x1: f64,
    y1: f64,
) -> Vec<Seg> {
    if (x0 - x1).abs() < 1e-12 && (y0 - y1).abs() < 1e-12 {
        return Vec::new();
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-12 || ry < 1e-12 {
        return vec![Seg::Linha(x1, y1)];
    }
    let (sen, cos) = graus.to_radians().sin_cos();
    let (dx, dy) = ((x0 - x1) / 2.0, (y0 - y1) / 2.0);
    let (x1l, y1l) = (cos * dx + sen * dy, -sen * dx + cos * dy);
    let lambda = (x1l * x1l) / (rx * rx) + (y1l * y1l) / (ry * ry);
    if lambda > 1.0 {
        let fator = lambda.sqrt();
        rx *= fator;
        ry *= fator;
    }
    let (rx2, ry2) = (rx * rx, ry * ry);
    let numerador = rx2 * ry2 - rx2 * y1l * y1l - ry2 * x1l * x1l;
    let denominador = rx2 * y1l * y1l + ry2 * x1l * x1l;
    let mut coef = if denominador == 0.0 {
        0.0
    } else {
        (numerador / denominador).max(0.0).sqrt()
    };
    if grande == varre {
        coef = -coef;
    }
    let (cxl, cyl) = (coef * rx * y1l / ry, -coef * ry * x1l / rx);
    let cx = cos * cxl - sen * cyl + (x0 + x1) / 2.0;
    let cy = sen * cxl + cos * cyl + (y0 + y1) / 2.0;

    let angulo = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let produto = ux * vx + uy * vy;
        let tamanho = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let a = (produto / tamanho).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            -a
        } else {
            a
        }
    };
    let (ux, uy) = ((x1l - cxl) / rx, (y1l - cyl) / ry);
    let (vx, vy) = ((-x1l - cxl) / rx, (-y1l - cyl) / ry);
    let teta1 = angulo(1.0, 0.0, ux, uy);
    let mut delta_total = angulo(ux, uy, vx, vy);
    if !varre && delta_total > 0.0 {
        delta_total -= 2.0 * PI;
    } else if varre && delta_total < 0.0 {
        delta_total += 2.0 * PI;
    }

    let partes = (delta_total.abs() / (PI / 2.0) - 1e-9).ceil().max(1.0) as usize;
    let delta = delta_total / partes as f64;
    let alfa = 4.0 / 3.0 * (delta / 4.0).tan();
    let ponto = |t: f64| {
        (
            cx + rx * t.cos() * cos - ry * t.sin() * sen,
            cy + rx * t.cos() * sen + ry * t.sin() * cos,
        )
    };
    let derivada = |t: f64| {
        (
            -rx * t.sin() * cos - ry * t.cos() * sen,
            -rx * t.sin() * sen + ry * t.cos() * cos,
        )
    };
    let mut segs = Vec::with_capacity(partes);
    let mut t = teta1;
    for i in 0..partes {
        let t2 = t + delta;
        let (p1x, p1y) = ponto(t);
        let (d1x, d1y) = derivada(t);
        let (p2x, p2y) = ponto(t2);
        let (d2x, d2y) = derivada(t2);
        // O último pedaço termina exatamente onde o SVG mandou, sem o erro acumulado das contas.
        let (fx, fy) = if i + 1 == partes {
            (x1, y1)
        } else {
            (p2x, p2y)
        };
        segs.push(Seg::Curva(
            p1x + alfa * d1x,
            p1y + alfa * d1y,
            p2x - alfa * d2x,
            p2y - alfa * d2y,
            fx,
            fy,
        ));
        t = t2;
    }
    segs
}

fn aplicar(cr: &cairo::Context, seg: Seg) {
    match seg {
        Seg::Mover(x, y) => cr.move_to(x, y),
        Seg::Linha(x, y) => cr.line_to(x, y),
        Seg::Curva(a, b, c, d, e, f) => cr.curve_to(a, b, c, d, e, f),
        Seg::Fechar => cr.close_path(),
    }
}

fn retangulo_redondo(cr: &cairo::Context, x: f64, y: f64, l: f64, a: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + l - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + l - r, y + a - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + a - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

/// Desenha o ícone num quadrado de `tamanho` px a partir da origem do `cr`, na cor dada (RGBA 0..1).
pub fn desenhar(cr: &cairo::Context, icone: Icone, tamanho: f64, cor: (f64, f64, f64, f64)) {
    let _ = cr.save();
    let escala = tamanho / 24.0;
    cr.scale(escala, escala);
    cr.set_source_rgba(cor.0, cor.1, cor.2, cor.3);
    cr.set_line_width(2.0);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for forma in icone.formas() {
        match *forma {
            Forma::Caminho(d) => {
                cr.new_path();
                for seg in analisar_caminho(d) {
                    aplicar(cr, seg);
                }
                let _ = cr.stroke();
            }
            Forma::Circulo(cx, cy, r) => {
                cr.new_sub_path();
                cr.arc(cx, cy, r, 0.0, 2.0 * PI);
                let _ = cr.stroke();
            }
            Forma::Ponto(cx, cy, r) => {
                cr.new_sub_path();
                cr.arc(cx, cy, r, 0.0, 2.0 * PI);
                let _ = cr.fill();
            }
            Forma::Retangulo(x, y, l, a, r) => {
                retangulo_redondo(cr, x, y, l, a, r);
                let _ = cr.stroke();
            }
        }
    }
    let _ = cr.restore();
}

#[cfg(test)]
mod testes {
    use super::*;
    use cairo::{Context, Format, ImageSurface};

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn comandos_absolutos_e_fechar() {
        let segs = analisar_caminho("M 10 10 L 20 20 Z");
        assert_eq!(
            segs,
            vec![Seg::Mover(10.0, 10.0), Seg::Linha(20.0, 20.0), Seg::Fechar]
        );
    }

    #[test]
    fn comandos_relativos_somam_a_posicao_atual() {
        let segs = analisar_caminho("m5 5 l5 0 v5 h-5 z");
        assert_eq!(
            segs,
            vec![
                Seg::Mover(5.0, 5.0),
                Seg::Linha(10.0, 5.0),
                Seg::Linha(10.0, 10.0),
                Seg::Linha(5.0, 10.0),
                Seg::Fechar
            ]
        );
    }

    #[test]
    fn numeros_colados_e_pares_implicitos() {
        let segs = analisar_caminho("M.5.5L-1.5-2");
        assert_eq!(segs, vec![Seg::Mover(0.5, 0.5), Seg::Linha(-1.5, -2.0)]);
        let segs = analisar_caminho("M0 0 10 10 20 0");
        assert_eq!(
            segs,
            vec![
                Seg::Mover(0.0, 0.0),
                Seg::Linha(10.0, 10.0),
                Seg::Linha(20.0, 0.0)
            ]
        );
        let segs = analisar_caminho("m0 0 10 10 5 5");
        assert_eq!(
            segs[2],
            Seg::Linha(15.0, 15.0),
            "pares extras de `m` são `l` relativos ao ponto anterior"
        );
    }

    #[test]
    fn curva_cubica_relativa_e_suave() {
        let segs = analisar_caminho("M0 0c1 2 3 4 5 6s2 2 4 0");
        assert_eq!(segs[1], Seg::Curva(1.0, 2.0, 3.0, 4.0, 5.0, 6.0));
        // O primeiro controle do `s` é o reflexo do segundo controle anterior (3,4) em (5,6): (7,8).
        assert_eq!(segs[2], Seg::Curva(7.0, 8.0, 7.0, 8.0, 9.0, 6.0));
    }

    #[test]
    fn quadratica_vira_cubica_com_os_mesmos_extremos() {
        let segs = analisar_caminho("M0 0Q6 6 12 0");
        let Seg::Curva(c1x, c1y, c2x, c2y, fx, fy) = segs[1] else {
            panic!("esperava curva");
        };
        assert!(perto(c1x, 4.0) && perto(c1y, 4.0));
        assert!(perto(c2x, 8.0) && perto(c2y, 4.0));
        assert_eq!((fx, fy), (12.0, 0.0));
    }

    fn cubica(p0: (f64, f64), c: (f64, f64, f64, f64, f64, f64), t: f64) -> (f64, f64) {
        let u = 1.0 - t;
        let f = |a: f64, b: f64, cc: f64, d: f64| {
            u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * cc + t * t * t * d
        };
        (f(p0.0, c.0, c.2, c.4), f(p0.1, c.1, c.3, c.5))
    }

    #[test]
    fn arco_de_um_quarto_de_volta_fica_na_circunferencia() {
        // Do topo (10,0) ao lado direito (20,10) de um círculo de raio 10 com centro (10,10).
        let segs = analisar_caminho("M10 0A10 10 0 0 1 20 10");
        assert_eq!(segs.len(), 2);
        let Seg::Curva(a, b, c, d, e, f) = segs[1] else {
            panic!("esperava curva");
        };
        assert_eq!((e, f), (20.0, 10.0));
        for t in [0.25, 0.5, 0.75] {
            let (px, py) = cubica((10.0, 0.0), (a, b, c, d, e, f), t);
            let raio = ((px - 10.0).powi(2) + (py - 10.0).powi(2)).sqrt();
            assert!((raio - 10.0).abs() < 0.02, "t={t}: raio {raio}");
        }
        // Passa pelo ponto a 45° do lado de fora, não pelo de dentro.
        let (mx, my) = cubica((10.0, 0.0), (a, b, c, d, e, f), 0.5);
        assert!(mx > 16.9 && my < 3.1, "{mx},{my}");
    }

    #[test]
    fn bandeira_de_varredura_escolhe_o_lado_do_arco() {
        let horario = analisar_caminho("M10 0A10 10 0 0 1 20 10");
        let anti = analisar_caminho("M10 0A10 10 0 0 0 20 10");
        let (Seg::Curva(a1, b1, ..), Seg::Curva(a2, b2, ..)) = (horario[1], anti[1]) else {
            panic!("esperava curvas");
        };
        assert!(
            a1 > 15.0 && b1 < 1.0,
            "horário sai para a direita: {a1},{b1}"
        );
        assert!(
            (a2 - 10.0).abs() < 1e-6 && b2 > 5.0,
            "anti-horário sai para baixo: {a2},{b2}"
        );
    }

    #[test]
    fn arco_de_meia_volta_vira_duas_curvas_e_termina_no_ponto_certo() {
        let segs = analisar_caminho("M0 10A10 10 0 0 1 20 10");
        assert_eq!(segs.len(), 3, "mover + 2 curvas");
        let Seg::Curva(.., fx, fy) = segs[2] else {
            panic!("esperava curva");
        };
        assert_eq!((fx, fy), (20.0, 10.0));
    }

    #[test]
    fn raio_pequeno_demais_e_corrigido_e_raio_zero_vira_linha() {
        let segs = analisar_caminho("M0 0A1 1 0 0 1 20 0");
        assert!(
            matches!(segs[1], Seg::Curva(..)),
            "o raio cresce até alcançar o ponto"
        );
        let reta = analisar_caminho("M0 0A0 5 0 0 1 20 0");
        assert_eq!(reta[1], Seg::Linha(20.0, 0.0));
    }

    #[test]
    fn texto_quebrado_devolve_o_que_deu_para_ler() {
        let segs = analisar_caminho("M1 1 L2 2 L3");
        assert_eq!(segs, vec![Seg::Mover(1.0, 1.0), Seg::Linha(2.0, 2.0)]);
        assert!(analisar_caminho("").is_empty());
        assert!(analisar_caminho("lixo").is_empty());
    }

    #[test]
    fn todo_icone_tem_forma_e_todo_caminho_se_le_inteiro() {
        for icone in Icone::TODOS {
            let formas = icone.formas();
            assert!(!formas.is_empty(), "{icone:?} sem desenho");
            for forma in formas {
                if let Forma::Caminho(d) = forma {
                    let (segs, completo) = analisar_completo(d);
                    assert!(completo, "{icone:?}: o leitor parou no meio de {d}");
                    assert!(!segs.is_empty(), "{icone:?}: {d}");
                    assert!(matches!(segs[0], Seg::Mover(..)), "{icone:?}: {d}");
                    assert!(
                        segs.iter().all(|s| match s {
                            Seg::Mover(x, y) | Seg::Linha(x, y) => x.is_finite() && y.is_finite(),
                            Seg::Curva(a, b, c, d, e, f) =>
                                [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
                            Seg::Fechar => true,
                        }),
                        "{icone:?}: coordenada inválida em {d}"
                    );
                }
            }
        }
    }

    #[test]
    fn caminhos_do_lapis_terminam_onde_o_lucide_manda() {
        let segs = analisar_caminho("m15 5 4 4");
        assert_eq!(segs, vec![Seg::Mover(15.0, 5.0), Seg::Linha(19.0, 9.0)]);
        let seta = analisar_caminho("M7 7h10v10");
        assert_eq!(
            seta,
            vec![
                Seg::Mover(7.0, 7.0),
                Seg::Linha(17.0, 7.0),
                Seg::Linha(17.0, 17.0)
            ]
        );
    }

    fn pixels_pintados(icone: Icone) -> usize {
        let mut s = ImageSurface::create(Format::ARgb32, 48, 48).unwrap();
        {
            let cr = Context::new(&s).unwrap();
            desenhar(&cr, icone, 48.0, (1.0, 1.0, 1.0, 1.0));
        }
        s.flush();
        let passo = s.stride() as usize;
        let dados = s.data().unwrap();
        (0..48)
            .flat_map(|y| (0..48).map(move |x| (x, y)))
            .filter(|&(x, y)| dados[y * passo + x * 4 + 3] > 0)
            .count()
    }

    #[test]
    fn todo_icone_pinta_algo_e_nao_a_tela_inteira() {
        for icone in Icone::TODOS {
            let n = pixels_pintados(icone);
            assert!(n > 40, "{icone:?} quase não pintou ({n} px)");
            assert!(n < 48 * 48 * 3 / 4, "{icone:?} pintou demais ({n} px)");
        }
    }

    #[test]
    fn a_cor_vem_de_fora_e_o_miolo_do_retangulo_fica_vazio() {
        let mut s = ImageSurface::create(Format::ARgb32, 24, 24).unwrap();
        {
            let cr = Context::new(&s).unwrap();
            desenhar(&cr, Icone::Retangulo, 24.0, (1.0, 0.0, 0.0, 1.0));
        }
        s.flush();
        let passo = s.stride() as usize;
        let dados = s.data().unwrap();
        // A borda do retângulo (x=3) é vermelha opaca; o miolo continua vazio.
        let borda = &dados[12 * passo + 3 * 4..12 * passo + 3 * 4 + 4];
        assert_eq!(
            (borda[2], borda[1], borda[0]),
            (255, 0, 0),
            "BGRA: vermelho"
        );
        assert_eq!(dados[12 * passo + 12 * 4 + 3], 0, "o miolo é transparente");
    }
}
