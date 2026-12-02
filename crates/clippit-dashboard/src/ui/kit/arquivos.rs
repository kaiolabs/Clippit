//! Seletor de arquivo e de pasta do sistema, com os mesmos botões e o mesmo jeito de responder em todas as telas.
//!
//! As telas só dizem o que querem (um arquivo, uma pasta, onde gravar) e recebem o caminho escolhido; quem
//! cancela não chama nada. A janela de cima é achada a partir do widget, para o seletor não abrir atrás de uma
//! janela que já está por cima da tela.

use crate::ui::janela_de_cima;
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Um filtro de arquivos: o nome que aparece no seletor e os padrões aceitos (`"*.gguf"`).
pub struct Filtro<'a> {
    pub nome: &'a str,
    pub padroes: &'a [&'a str],
}

/// Escolher um arquivo que já existe.
pub fn escolher_arquivo(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    filtro: Option<Filtro>,
    ao_escolher: impl Fn(PathBuf) + 'static,
) {
    abrir(
        pai,
        titulo,
        gtk::FileChooserAction::Open,
        |seletor| {
            if let Some(filtro) = filtro {
                let f = gtk::FileFilter::new();
                f.set_name(Some(filtro.nome));
                for padrao in filtro.padroes {
                    f.add_pattern(padrao);
                }
                seletor.add_filter(&f);
            }
        },
        ao_escolher,
    );
}

/// Escolher uma pasta.
pub fn escolher_pasta(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    ao_escolher: impl Fn(PathBuf) + 'static,
) {
    abrir(
        pai,
        titulo,
        gtk::FileChooserAction::SelectFolder,
        |_| {},
        ao_escolher,
    );
}

/// Escolher onde gravar um arquivo novo, já com um nome sugerido.
pub fn salvar_como(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    nome_sugerido: &str,
    ao_escolher: impl Fn(PathBuf) + 'static,
) {
    abrir(
        pai,
        titulo,
        gtk::FileChooserAction::Save,
        |seletor| seletor.set_current_name(nome_sugerido),
        ao_escolher,
    );
}

fn abrir(
    pai: &impl IsA<gtk::Widget>,
    titulo: &str,
    acao: gtk::FileChooserAction,
    configurar: impl FnOnce(&gtk::FileChooserNative),
    ao_escolher: impl Fn(PathBuf) + 'static,
) {
    let rotulo = match acao {
        gtk::FileChooserAction::Save => t!("kit.salvar"),
        _ => t!("kit.escolher"),
    };
    let janela = janela_de_cima(pai);
    let seletor = gtk::FileChooserNative::new(
        Some(titulo),
        janela.as_ref(),
        acao,
        Some(&rotulo),
        Some(&t!("kit.cancelar")),
    );
    configurar(&seletor);
    // O seletor precisa continuar vivo até responder: quem o segura é a própria resposta, que o solta no fim.
    let guarda = Rc::new(RefCell::new(Some(seletor.clone())));
    seletor.connect_response(move |s, resposta| {
        if resposta == gtk::ResponseType::Accept {
            if let Some(caminho) = s.file().and_then(|f| f.path()) {
                ao_escolher(caminho);
            }
        }
        guarda.borrow_mut().take();
    });
    seletor.show();
}
