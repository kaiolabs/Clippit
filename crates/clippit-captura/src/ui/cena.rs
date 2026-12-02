//! O widget que mostra a tela congelada, escurece o que está fora da seleção e desenha a borda e as alças.
//!
//! Desenha com nós do GSK (a imagem vira uma textura da GPU), então arrastar a seleção numa tela 4K
//! continua fluido: a cada quadro só mudam quatro retângulos escuros e a borda.

use crate::anotacao::{desenho, Anotacao};
use crate::geometria::{Alca, Retangulo};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::RefCell;

/// Lado (px) do quadradinho de cada alça.
pub const LADO_ALCA: f64 = 9.0;
/// Espessura (px) da borda da seleção, por fora da área capturada.
const BORDA: f32 = 2.0;
/// Quanto a tela fora da seleção escurece.
const ESCURECER: f32 = 0.55;

fn azul() -> gdk::RGBA {
    gdk::RGBA::new(0.298, 0.616, 1.0, 1.0)
}

/// O que a cena precisa saber para desenhar o quadro.
#[derive(Clone, Default)]
pub struct Visao {
    /// A área escolhida, em pixels lógicos da janela.
    pub selecao: Option<Retangulo>,
    /// Desenha as oito alças em volta da seleção.
    pub alcas: bool,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Cena {
        pub textura: RefCell<Option<gdk::Texture>>,
        pub visao: RefCell<Visao>,
        /// O desenho que está sendo feito (botão apertado), por cima da imagem.
        pub previa: RefCell<Option<Anotacao>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Cena {
        const NAME: &'static str = "ClippitCapturaCena";
        type Type = super::Cena;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Cena {}

    impl WidgetImpl for Cena {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let (w, h) = (widget.width() as f32, widget.height() as f32);
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let tudo = graphene::Rect::new(0.0, 0.0, w, h);
            if let Some(textura) = self.textura.borrow().as_ref() {
                snapshot.append_scaled_texture(textura, gsk::ScalingFilter::Linear, &tudo);
            }

            let escuro = gdk::RGBA::new(0.0, 0.0, 0.0, ESCURECER);
            let visao = self.visao.borrow();
            let Some(sel) = visao.selecao else {
                snapshot.append_color(&escuro, &tudo);
                return;
            };
            let (x, y) = (sel.x as f32, sel.y as f32);
            let (l, a) = (sel.largura as f32, sel.altura as f32);
            let retangulo =
                |x: f32, y: f32, l: f32, a: f32| graphene::Rect::new(x, y, l.max(0.0), a.max(0.0));

            // O desenho em andamento só aparece dentro da seleção, como vai sair na imagem.
            if let Some(previa) = self.previa.borrow().as_ref() {
                snapshot.push_clip(&retangulo(x, y, l, a));
                let cr = snapshot.append_cairo(&tudo);
                let _ = desenho::desenhar_previa(&cr, previa);
                snapshot.pop();
            }

            // Quatro faixas escuras em volta da seleção (a área capturada fica com o brilho original).
            snapshot.append_color(&escuro, &retangulo(0.0, 0.0, w, y));
            snapshot.append_color(&escuro, &retangulo(0.0, y + a, w, h - y - a));
            snapshot.append_color(&escuro, &retangulo(0.0, y, x, a));
            snapshot.append_color(&escuro, &retangulo(x + l, y, w - x - l, a));

            // Borda azul por fora da seleção.
            let borda = azul();
            snapshot.append_color(
                &borda,
                &retangulo(x - BORDA, y - BORDA, l + 2.0 * BORDA, BORDA),
            );
            snapshot.append_color(&borda, &retangulo(x - BORDA, y + a, l + 2.0 * BORDA, BORDA));
            snapshot.append_color(&borda, &retangulo(x - BORDA, y, BORDA, a));
            snapshot.append_color(&borda, &retangulo(x + l, y, BORDA, a));

            if visao.alcas {
                let lado = LADO_ALCA as f32;
                let branco = gdk::RGBA::new(1.0, 1.0, 1.0, 1.0);
                for alca in Alca::TODAS {
                    let p = alca.posicao(&sel);
                    let (px, py) = (p.x as f32 - lado / 2.0, p.y as f32 - lado / 2.0);
                    snapshot.append_color(&borda, &retangulo(px, py, lado, lado));
                    snapshot.append_color(
                        &branco,
                        &retangulo(px + 1.5, py + 1.5, lado - 3.0, lado - 3.0),
                    );
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct Cena(ObjectSubclass<imp::Cena>) @extends gtk::Widget;
}

impl Cena {
    pub fn novo(textura: gdk::Texture) -> Self {
        let cena: Self = glib::Object::new();
        *cena.imp().textura.borrow_mut() = Some(textura);
        cena.set_hexpand(true);
        cena.set_vexpand(true);
        cena
    }

    pub fn definir_visao(&self, visao: Visao) {
        *self.imp().visao.borrow_mut() = visao;
        self.queue_draw();
    }

    /// Troca a imagem mostrada (depois de desenhar, desfazer ou refazer).
    pub fn definir_textura(&self, textura: gdk::Texture) {
        *self.imp().textura.borrow_mut() = Some(textura);
        self.queue_draw();
    }

    /// Mostra (ou tira, com `None`) o desenho que ainda está sendo feito.
    pub fn definir_previa(&self, previa: Option<Anotacao>) {
        *self.imp().previa.borrow_mut() = previa;
        self.queue_draw();
    }
}
