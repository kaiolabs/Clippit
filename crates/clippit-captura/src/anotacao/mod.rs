//! As anotações da captura: o que se desenha por cima da imagem (modelo), como se desenha (cairo) e a
//! lista com desfazer e refazer (editor). Sem GTK aqui, para testar sem tela.

pub mod cor;
pub mod desenho;
pub mod editor;
pub mod modelo;
pub mod prancheta;

pub use cor::Cor;
pub use editor::Editor;
pub use modelo::{Anotacao, Estilo, Ferramenta};
pub use prancheta::{Prancheta, Resultado};
