//! QA visual da página Regras (fora do fluxo principal do painel).

use crate::ui::qa_visual::{bombear, salvar, salvar_tela};
use crate::ui::regras::create_page;
use adw::prelude::*;
use clippit_core::rules::{
    arquivo_regras_path, gravar_arquivo, ArquivoRegras, FazerToml, QuandoToml, RegraToml,
};
use gtk::prelude::*;
use libadwaita as adw;

fn fixture_regras() -> ArquivoRegras {
    ArquivoRegras {
        regra: vec![
            RegraToml {
                nome: "Aparar URLs longas".into(),
                ativa: true,
                reescrever: false,
                quando: QuandoToml {
                    app: String::new(),
                    tipo: "url".into(),
                    contem: "example.com".into(),
                    regex: String::new(),
                },
                fazer: vec![
                    FazerToml::Nome("limpar_url".into()),
                    FazerToml::Nome("aparar".into()),
                ],
                de: String::new(),
                para: String::new(),
            },
            RegraToml {
                nome: "Ignorar clipboard de teste".into(),
                ativa: false,
                reescrever: false,
                quando: QuandoToml {
                    app: "test-app".into(),
                    ..QuandoToml::default()
                },
                fazer: vec![FazerToml::Nome("ignorar".into())],
                de: String::new(),
                para: String::new(),
            },
            RegraToml {
                nome: "Bloquear segredo".into(),
                ativa: true,
                reescrever: false,
                quando: QuandoToml {
                    regex: "BEGIN.*PRIVATE".into(),
                    ..QuandoToml::default()
                },
                fazer: vec![FazerToml::Nome("ignorar".into())],
                de: String::new(),
                para: String::new(),
            },
        ],
    }
}

pub(crate) fn desenhar(pasta: &str, prefixo: &str, largura: i32, altura: i32) {
    let path = arquivo_regras_path();
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    gravar_arquivo(&path, &fixture_regras()).expect("gravar fixture QA");

    let janela = adw::Window::builder()
        .default_width(largura)
        .default_height(altura)
        .build();
    janela.add_css_class("clippit-dashboard");
    let conteudo = create_page();
    janela.set_content(Some(&conteudo));
    janela.present();
    bombear(2500);
    salvar_tela(&janela, pasta, prefixo, "privacidade-regras-cheia");
    janela.close();

    let btn = gtk::Button::new();
    let j = crate::ui::regras::qa_abrir_editor(&btn);
    j.add_css_class("clippit-dashboard");
    j.set_default_size(largura, altura);
    bombear(1200);
    let arquivo = format!("{pasta}/{prefixo}-privacidade-regras-editar.png");
    assert!(salvar(&j, &arquivo), "não desenhou {arquivo}");
    j.close();
    let _ = std::fs::remove_file(&path);
}
