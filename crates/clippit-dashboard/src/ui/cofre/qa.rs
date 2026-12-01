//! QA visual da página Cofre (estados extras além do desenho padrão do painel).

use super::ipc::ClienteCofre;
use super::page::create_page_for;
use super::testes::DaemonFalso;
use crate::ui::qa_visual::{bombear, salvar};
use adw::prelude::*;
use clippit_ipc::secret::Secret;
use libadwaita as adw;
fn pagina_em_janela(cliente: ClienteCofre, largura: i32, altura: i32) -> adw::Window {
    let janela = adw::Window::builder()
        .default_width(largura)
        .default_height(altura)
        .build();
    janela.add_css_class("clippit-dashboard");
    let conteudo = create_page_for(cliente);
    let clamp = adw::ClampScrollable::new();
    clamp.set_child(Some(&conteudo));
    janela.set_content(Some(&clamp));
    janela.present();
    bombear(2000);
    janela
}

fn gravar(janela: &adw::Window, pasta: &str, prefixo: &str, nome: &str) {
    let arquivo = format!("{pasta}/{prefixo}-privacidade-cofre-{nome}.png");
    let mut ok = salvar(janela, &arquivo);
    for _ in 0..4 {
        if ok {
            break;
        }
        bombear(600);
        ok = salvar(janela, &arquivo);
    }
    assert!(ok, "não desenhou {arquivo}");
}

pub(crate) fn desenhar(pasta: &str, prefixo: &str, largura: i32, altura: i32) {
    let daemon = DaemonFalso::subir();
    let cliente = ClienteCofre::com_caminho(&daemon.nome);
    let j = pagina_em_janela(cliente.clone(), largura, altura);
    gravar(&j, pasta, prefixo, "sem");
    j.close();

    cliente.criar(Secret::new("senha-teste-qa")).ok();
    cliente.travar().ok();
    let j = pagina_em_janela(cliente.clone(), largura, altura);
    gravar(&j, pasta, prefixo, "travado");
    j.close();

    cliente.destravar(Secret::new("senha-teste-qa")).ok();
    let _ = cliente.adicionar_texto(
        Secret::new("texto de exemplo (inventado)"),
        "Nota de teste",
        "manual",
    );
    let _ = cliente.adicionar_texto(
        Secret::new("outro texto fictício"),
        "Cartão de exemplo (inventado)",
        "historico",
    );
    let _ = cliente.adicionar_texto(Secret::new("mais um"), "Item três", "manual");
    let _ = cliente.adicionar_texto(Secret::new("quarto"), "Item quatro", "importado");
    let j = pagina_em_janela(cliente.clone(), largura, altura);
    gravar(&j, pasta, prefixo, "aberto");
    j.close();

    cliente.travar().ok();
    cliente.destravar(Secret::new("senha-teste-qa")).ok();
    for id in cliente.listar().unwrap_or_default() {
        let _ = cliente.remover(&id.id);
    }
    let j = pagina_em_janela(cliente.clone(), largura, altura);
    gravar(&j, pasta, prefixo, "vazio");
    j.close();

    drop(daemon);
    let morto = ClienteCofre::com_caminho(format!(
        "/tmp/clippit-qa-cofre-morto-{}.sock",
        std::process::id()
    ));
    let j = pagina_em_janela(morto, largura, altura);
    gravar(&j, pasta, prefixo, "fora-do-ar");
    j.close();
}
