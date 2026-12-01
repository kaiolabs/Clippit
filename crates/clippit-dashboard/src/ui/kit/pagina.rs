//! Esqueleto único de página: rolagem, largura máxima centralizada e espaçamento padrão entre os grupos.

use adw::prelude::*;
use libadwaita as adw;

/// Largura máxima do conteúdo, em `sp` (acompanha o tamanho do texto do sistema). Acima disso o conteúdo fica
/// centralizado; abaixo, ocupa a janela toda até o `LIMIAR_SP`.
const LARGURA_MAXIMA_SP: i32 = 800;
const LIMIAR_SP: i32 = 560;
const ESPACO_ENTRE_GRUPOS: i32 = 24;
const MARGEM_LATERAL: i32 = 24;
const MARGEM_VERTICAL: i32 = 24;

/// Uma página do painel: grupos empilhados dentro de uma coluna centralizada que rola.
pub struct Pagina {
    conteudo: gtk::Box,
}

impl Pagina {
    pub fn nova() -> Self {
        let conteudo = gtk::Box::new(gtk::Orientation::Vertical, ESPACO_ENTRE_GRUPOS);
        conteudo.set_margin_top(MARGEM_VERTICAL);
        conteudo.set_margin_bottom(MARGEM_VERTICAL);
        conteudo.set_margin_start(MARGEM_LATERAL);
        conteudo.set_margin_end(MARGEM_LATERAL);
        Self { conteudo }
    }

    /// Acrescenta um bloco (grupo de linhas, aviso, estado vazio…) no fim da página.
    pub fn com(self, bloco: &impl IsA<gtk::Widget>) -> Self {
        self.conteudo.append(bloco);
        self
    }

    /// Acrescenta um bloco depois de a página já ter sido montada em partes (por exemplo, dentro de um laço).
    pub fn adicionar(&self, bloco: &impl IsA<gtk::Widget>) {
        self.conteudo.append(bloco);
    }

    pub fn construir(self) -> gtk::Widget {
        let coluna = adw::Clamp::builder()
            .maximum_size(LARGURA_MAXIMA_SP)
            .tightening_threshold(LIMIAR_SP)
            .unit(adw::LengthUnit::Sp)
            .child(&self.conteudo)
            .build();
        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&coluna)
            .build()
            .upcast()
    }
}
