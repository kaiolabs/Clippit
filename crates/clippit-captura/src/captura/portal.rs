//! Captura pelo portal `org.freedesktop.portal.Screenshot`: o caminho que KDE, X11 e qualquer desktop
//! moderno entendem. Devolve uma imagem só (todos os monitores juntos), que aqui é recortada por monitor.
//!
//! O portal pode abrir uma janela de permissão na primeira vez; por isso este é o último método tentado.

use super::imagem::{carregar_png, recortar};
use super::InfoMonitor;
use crate::geometria::{monitor_na_imagem, uniao_de, Retangulo};
use anyhow::{anyhow, Context, Result};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const NOME: &str = "org.freedesktop.portal.Desktop";
const CAMINHO: &str = "/org/freedesktop/portal/desktop";
/// Quanto esperar a resposta do portal (inclui o tempo de alguém aprovar a permissão).
const LIMITE_S: u32 = 45;

/// `file:///home/x/a%20b.png` → `/home/x/a b.png`.
pub fn uri_para_caminho(uri: &str) -> Option<PathBuf> {
    gio::File::for_uri(uri).path()
}

/// Lê o sinal `Response(u, a{sv})` do portal e devolve o caminho da imagem.
pub fn interpretar_resposta(parametros: &glib::Variant) -> Result<PathBuf> {
    let (codigo, resultados) = parametros
        .get::<(u32, glib::VariantDict)>()
        .ok_or_else(|| anyhow!("resposta do portal em formato inesperado"))?;
    match codigo {
        0 => {}
        1 => return Err(anyhow!("a captura foi cancelada no portal")),
        _ => return Err(anyhow!("o portal recusou a captura (código {codigo})")),
    }
    let uri = resultados
        .lookup::<String>("uri")
        .map_err(|e| anyhow!("o campo uri do portal veio errado: {e}"))?
        .ok_or_else(|| anyhow!("o portal respondeu sem o endereço da imagem"))?;
    uri_para_caminho(&uri)
        .ok_or_else(|| anyhow!("o portal devolveu um endereço sem caminho: {uri}"))
}

/// Pede a captura ao portal e espera a resposta, deixando o laço principal rodar.
fn pedir_imagem() -> Result<PathBuf> {
    let conexao = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .context("conectar ao barramento da sessão")?;
    let nome_unico = conexao
        .unique_name()
        .ok_or_else(|| anyhow!("o barramento não deu nome à conexão"))?;
    let remetente = nome_unico.trim_start_matches(':').replace('.', "_");
    let token = format!("clippit_captura_{}", std::process::id());
    let pedido = format!("/org/freedesktop/portal/desktop/request/{remetente}/{token}");

    let laco = glib::MainLoop::new(None, false);
    let resposta: Rc<RefCell<Option<Result<PathBuf>>>> = Rc::default();
    // Assina antes de chamar: o portal pode responder antes de a chamada voltar.
    let assinatura = conexao.signal_subscribe(
        Some(NOME),
        Some("org.freedesktop.portal.Request"),
        Some("Response"),
        Some(&pedido),
        None,
        gio::DBusSignalFlags::NONE,
        {
            let laco = laco.clone();
            let resposta = resposta.clone();
            move |_, _, _, _, _, parametros| {
                *resposta.borrow_mut() = Some(interpretar_resposta(parametros));
                laco.quit();
            }
        },
    );

    let opcoes = glib::VariantDict::new(None);
    opcoes.insert("handle_token", token.as_str());
    opcoes.insert("interactive", false);
    let parametros = glib::Variant::tuple_from_iter(["".to_variant(), opcoes.end()]);
    let chamada = conexao.call_sync(
        Some(NOME),
        CAMINHO,
        "org.freedesktop.portal.Screenshot",
        "Screenshot",
        Some(&parametros),
        None,
        gio::DBusCallFlags::NONE,
        10_000,
        gio::Cancellable::NONE,
    );
    if let Err(erro) = chamada {
        conexao.signal_unsubscribe(assinatura);
        return Err(anyhow!("chamar o portal de captura: {erro}"));
    }

    let relogio = glib::timeout_add_seconds_local_once(LIMITE_S, {
        let laco = laco.clone();
        move || laco.quit()
    });
    if resposta.borrow().is_none() {
        laco.run();
    }
    relogio.remove();
    conexao.signal_unsubscribe(assinatura);
    let recebida = resposta.borrow_mut().take();
    recebida.unwrap_or_else(|| Err(anyhow!("o portal não respondeu em {LIMITE_S} s")))
}

pub fn capturar(monitores: &[InfoMonitor]) -> Result<Vec<cairo::ImageSurface>> {
    let caminho = pedir_imagem()?;
    let inteira = carregar_png(&caminho);
    // A imagem do portal foi pedida por nós e não deve ficar no disco do usuário.
    let _ = std::fs::remove_file(&caminho);
    let inteira = inteira?;

    let geometrias: Vec<Retangulo> = monitores.iter().map(|m| m.geometria).collect();
    let uniao = uniao_de(&geometrias);
    let (largura, altura) = (
        inteira.width().max(0) as u32,
        inteira.height().max(0) as u32,
    );
    monitores
        .iter()
        .enumerate()
        .map(|(i, monitor)| {
            let area = monitor_na_imagem(&monitor.geometria, &uniao, largura, altura)
                .ok_or_else(|| anyhow!("o monitor {i} ficou fora da imagem do portal"))?;
            recortar(&inteira, area)
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn resposta(codigo: u32, uri: Option<&str>) -> glib::Variant {
        let dados = glib::VariantDict::new(None);
        if let Some(uri) = uri {
            dados.insert("uri", uri);
        }
        glib::Variant::tuple_from_iter([codigo.to_variant(), dados.end()])
    }

    #[test]
    fn uri_vira_caminho_decodificando_o_escape() {
        assert_eq!(
            uri_para_caminho("file:///tmp/a%20b.png"),
            Some(PathBuf::from("/tmp/a b.png"))
        );
        assert_eq!(uri_para_caminho("https://exemplo.com/a.png"), None);
    }

    #[test]
    fn resposta_de_sucesso_traz_o_caminho() {
        let caminho = interpretar_resposta(&resposta(0, Some("file:///tmp/shot.png"))).unwrap();
        assert_eq!(caminho, PathBuf::from("/tmp/shot.png"));
    }

    #[test]
    fn cancelar_e_recusar_dao_mensagens_diferentes() {
        let cancelada = interpretar_resposta(&resposta(1, None)).unwrap_err();
        assert!(cancelada.to_string().contains("cancelada"), "{cancelada}");
        let recusada = interpretar_resposta(&resposta(2, None)).unwrap_err();
        assert!(recusada.to_string().contains("recusou"), "{recusada}");
    }

    #[test]
    fn sucesso_sem_uri_e_resposta_malformada_dao_erro() {
        let sem_uri = interpretar_resposta(&resposta(0, None)).unwrap_err();
        assert!(sem_uri.to_string().contains("sem o endereço"), "{sem_uri}");
        let torta = interpretar_resposta(&"nada".to_variant()).unwrap_err();
        assert!(torta.to_string().contains("formato inesperado"), "{torta}");
    }
}
