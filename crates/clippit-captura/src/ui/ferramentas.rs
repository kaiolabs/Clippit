//! A barra de ferramentas (em pé, ao lado da seleção): as dez ferramentas, cor e espessura, desfazer e
//! refazer. Aqui só se montam os widgets e se espelha o estado neles; quem decide o que cada um faz é a
//! sessão.

use super::icone;
use crate::anotacao::cor::{Cor, PALETA};
use crate::anotacao::modelo::{Estilo, Ferramenta, ESPESSURA_MAXIMA, ESPESSURA_MINIMA};
use crate::icones::{self, Icone};
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::Cell;
use std::f64::consts::TAU;
use std::rc::Rc;

/// Quantas cores por fileira no seletor.
const CORES_POR_FILEIRA: i32 = 6;

pub struct BarraFerramentas {
    pub raiz: gtk::Box,
    pub ferramentas: Vec<(Ferramenta, gtk::ToggleButton)>,
    /// O botão e a bolinha de cada cor da paleta.
    pub cores: Vec<(Cor, gtk::Button, gtk::DrawingArea)>,
    pub espessura: gtk::Scale,
    pub preenchido: gtk::CheckButton,
    pub desfazer: gtk::Button,
    pub refazer: gtk::Button,
    /// Ligado enquanto o estado é espelhado nos widgets: os sinais deles não devem virar comandos.
    pub sincronizando: Rc<Cell<bool>>,
    cor_atual: Rc<Cell<Cor>>,
    seletor: gtk::DrawingArea,
}

pub fn icone_da(ferramenta: Ferramenta) -> Icone {
    match ferramenta {
        Ferramenta::Selecionar => Icone::Selecionar,
        Ferramenta::Lapis => Icone::Lapis,
        Ferramenta::Linha => Icone::Linha,
        Ferramenta::Seta => Icone::Seta,
        Ferramenta::Retangulo => Icone::Retangulo,
        Ferramenta::Elipse => Icone::Elipse,
        Ferramenta::Marcador => Icone::Marcador,
        Ferramenta::Texto => Icone::Texto,
        Ferramenta::Mosaico => Icone::Mosaico,
        Ferramenta::Passos => Icone::Passos,
    }
}

/// O texto da dica de cada ferramenta, com a tecla de atalho.
pub fn dica_da(ferramenta: Ferramenta) -> String {
    let texto = match ferramenta {
        Ferramenta::Selecionar => t!("captura.ferramenta_selecionar"),
        Ferramenta::Lapis => t!("captura.ferramenta_lapis"),
        Ferramenta::Linha => t!("captura.ferramenta_linha"),
        Ferramenta::Seta => t!("captura.ferramenta_seta"),
        Ferramenta::Retangulo => t!("captura.ferramenta_retangulo"),
        Ferramenta::Elipse => t!("captura.ferramenta_elipse"),
        Ferramenta::Marcador => t!("captura.ferramenta_marcador"),
        Ferramenta::Texto => t!("captura.ferramenta_texto"),
        Ferramenta::Mosaico => t!("captura.ferramenta_mosaico"),
        Ferramenta::Passos => t!("captura.ferramenta_passos"),
    };
    texto.into_owned()
}

/// A bolinha de uma cor da paleta; o anel azul aparece quando o botão tem a classe `marcada`.
fn amostra(cor: Cor) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(26)
        .content_height(26)
        .can_target(false)
        .build();
    area.set_draw_func(move |area, cr, largura, altura| {
        let (cx, cy) = (f64::from(largura) / 2.0, f64::from(altura) / 2.0);
        let raio = f64::from(largura.min(altura)) / 2.0 - 4.0;
        let (r, g, b, a) = cor.cairo();
        cr.set_source_rgba(r, g, b, a);
        cr.arc(cx, cy, raio, 0.0, TAU);
        let _ = cr.fill_preserve();
        // Um fio claro: o preto sumiria no fundo escuro do seletor.
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.25);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        if area.has_css_class("marcada") {
            cr.set_source_rgba(0.298, 0.616, 1.0, 1.0);
            cr.set_line_width(2.0);
            cr.arc(cx, cy, raio + 3.0, 0.0, TAU);
            let _ = cr.stroke();
        }
    });
    area
}

/// O ícone da paleta com uma bolinha da cor atual no canto.
fn seletor_de_cor(cor: Rc<Cell<Cor>>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(20)
        .content_height(20)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .can_target(false)
        .build();
    area.set_draw_func(move |area, cr, largura, altura| {
        let lado = f64::from(largura.min(altura));
        let c = area.style_context().color();
        icones::desenhar(
            cr,
            Icone::Paleta,
            lado,
            (
                f64::from(c.red()),
                f64::from(c.green()),
                f64::from(c.blue()),
                f64::from(c.alpha()),
            ),
        );
        let (r, g, b, a) = cor.get().cairo();
        let (cx, cy) = (lado - 4.5, lado - 4.5);
        cr.arc(cx, cy, 5.0, 0.0, TAU);
        cr.set_source_rgba(0.11, 0.11, 0.125, 1.0);
        let _ = cr.fill();
        cr.arc(cx, cy, 3.6, 0.0, TAU);
        cr.set_source_rgba(r, g, b, a);
        let _ = cr.fill();
    });
    area
}

pub fn barra_ferramentas() -> BarraFerramentas {
    let raiz = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes(["captura-barra"])
        .visible(false)
        .build();

    let mut ferramentas: Vec<(Ferramenta, gtk::ToggleButton)> = Vec::new();
    for ferramenta in Ferramenta::TODAS {
        let botao = icone::botao_alternavel(icone_da(ferramenta), &dica_da(ferramenta));
        if let Some((_, primeiro)) = ferramentas.first() {
            botao.set_group(Some(primeiro));
        }
        raiz.append(&botao);
        ferramentas.push((ferramenta, botao));
        if ferramenta == Ferramenta::Selecionar {
            raiz.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
    }
    if let Some((_, selecionar)) = ferramentas.first() {
        selecionar.set_active(true);
    }
    raiz.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // Cor, espessura e preenchimento ficam num seletor que abre ao lado.
    let cor_atual = Rc::new(Cell::new(Estilo::default().cor));
    let seletor = seletor_de_cor(cor_atual.clone());
    let grade = gtk::Grid::builder()
        .row_spacing(4)
        .column_spacing(4)
        .build();
    let mut cores = Vec::new();
    for (i, cor) in PALETA.iter().enumerate() {
        let bolinha = amostra(*cor);
        let botao = gtk::Button::builder()
            .child(&bolinha)
            .css_classes(["captura-cor"])
            .focusable(false)
            .focus_on_click(false)
            .tooltip_text(cor.hex())
            .build();
        botao.update_property(&[gtk::accessible::Property::Label(&cor.hex())]);
        let (coluna, linha) = (i as i32 % CORES_POR_FILEIRA, i as i32 / CORES_POR_FILEIRA);
        grade.attach(&botao, coluna, linha, 1, 1);
        cores.push((*cor, botao, bolinha));
    }
    let espessura = gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        ESPESSURA_MINIMA,
        ESPESSURA_MAXIMA,
        1.0,
    );
    espessura.set_digits(0);
    espessura.set_draw_value(true);
    espessura.set_value_pos(gtk::PositionType::Right);
    espessura.set_hexpand(true);
    espessura.set_width_request(150);
    let linha_espessura = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .build();
    linha_espessura.append(
        &gtk::Label::builder()
            .label(t!("captura.espessura").into_owned())
            .halign(gtk::Align::Start)
            .build(),
    );
    linha_espessura.append(&espessura);
    let preenchido = gtk::CheckButton::with_label(&t!("captura.preenchido"));
    let conteudo = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .build();
    conteudo.append(&grade);
    conteudo.append(&linha_espessura);
    conteudo.append(&preenchido);
    let popover = gtk::Popover::builder()
        .child(&conteudo)
        .css_classes(["captura-popover"])
        .build();
    let menu = gtk::MenuButton::builder()
        .child(&seletor)
        .popover(&popover)
        .direction(gtk::ArrowType::Left)
        .tooltip_text(t!("captura.acao_cor").into_owned())
        .focusable(false)
        .focus_on_click(false)
        .build();
    menu.update_property(&[gtk::accessible::Property::Label(&t!("captura.acao_cor"))]);
    raiz.append(&menu);
    raiz.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let desfazer = icone::botao(Icone::Desfazer, &t!("captura.acao_desfazer"));
    let refazer = icone::botao(Icone::Refazer, &t!("captura.acao_refazer"));
    desfazer.set_sensitive(false);
    refazer.set_sensitive(false);
    raiz.append(&desfazer);
    raiz.append(&refazer);

    BarraFerramentas {
        raiz,
        ferramentas,
        cores,
        espessura,
        preenchido,
        desfazer,
        refazer,
        sincronizando: Rc::new(Cell::new(false)),
        cor_atual,
        seletor,
    }
}

impl BarraFerramentas {
    /// Leva o estado da sessão para os widgets sem que eles o devolvam como comando.
    pub fn sincronizar(
        &self,
        ferramenta: Ferramenta,
        estilo: Estilo,
        pode_desfazer: bool,
        pode_refazer: bool,
    ) {
        self.sincronizando.set(true);
        // Ligar um botão do grupo desliga os outros sozinho.
        if let Some((_, botao)) = self.ferramentas.iter().find(|(f, _)| *f == ferramenta) {
            if !botao.is_active() {
                botao.set_active(true);
            }
        }
        for (cor, botao, bolinha) in &self.cores {
            if *cor == estilo.cor {
                botao.add_css_class("marcada");
                bolinha.add_css_class("marcada");
            } else {
                botao.remove_css_class("marcada");
                bolinha.remove_css_class("marcada");
            }
            bolinha.queue_draw();
        }
        if (self.espessura.value() - estilo.espessura).abs() > f64::EPSILON {
            self.espessura.set_value(estilo.espessura);
        }
        if self.preenchido.is_active() != estilo.preenchido {
            self.preenchido.set_active(estilo.preenchido);
        }
        self.preenchido
            .set_sensitive(ferramenta.aceita_preenchimento());
        self.cor_atual.set(estilo.cor);
        self.seletor.queue_draw();
        self.desfazer.set_sensitive(pode_desfazer);
        self.refazer.set_sensitive(pode_refazer);
        self.sincronizando.set(false);
    }
}
