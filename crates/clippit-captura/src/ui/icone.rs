//! Ícone como widget: um `DrawingArea` que pinta o desenho do Lucide na cor (`color`) do CSS do pai.
//! Assim o ícone muda de cor junto com o botão (cinza, branco no hover, azul quando marcado).

use crate::icones::{self, Icone};
use gtk::prelude::*;

pub fn widget(icone: Icone, tamanho: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(tamanho)
        .content_height(tamanho)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .can_target(false)
        .build();
    area.set_draw_func(move |area, cr, largura, altura| {
        let cor = area.style_context().color();
        let lado = f64::from(largura.min(altura));
        let _ = cr.save();
        cr.translate(
            (f64::from(largura) - lado) / 2.0,
            (f64::from(altura) - lado) / 2.0,
        );
        icones::desenhar(
            cr,
            icone,
            lado,
            (
                f64::from(cor.red()),
                f64::from(cor.green()),
                f64::from(cor.blue()),
                f64::from(cor.alpha()),
            ),
        );
        let _ = cr.restore();
    });
    area
}

/// Botão só com o ícone, que não rouba o foco do teclado (Enter e Esc continuam valendo para a captura).
pub fn botao(icone: Icone, dica: &str) -> gtk::Button {
    let botao = gtk::Button::builder()
        .child(&widget(icone, 18))
        .tooltip_text(dica)
        .focusable(false)
        .focus_on_click(false)
        .build();
    botao.update_property(&[gtk::accessible::Property::Label(dica)]);
    botao
}

/// Botão marcável só com o ícone (as ferramentas), com as mesmas regras do [`botao`].
pub fn botao_alternavel(icone: Icone, dica: &str) -> gtk::ToggleButton {
    let botao = gtk::ToggleButton::builder()
        .child(&widget(icone, 18))
        .tooltip_text(dica)
        .focusable(false)
        .focus_on_click(false)
        .build();
    botao.update_property(&[gtk::accessible::Property::Label(dica)]);
    botao
}
