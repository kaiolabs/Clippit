//! `clippit-captura`: captura de tela do Clippit (atalho padrão Alt+P).
//!
//! Congela a tela, deixa arrastar uma área, anotar, copiar ou salvar. Funciona em GNOME, Hyprland, Sway,
//! niri, KDE e X11: só o jeito de tirar a foto da tela muda (ver `captura/`). É um programa à parte, e quem
//! o chama (extensão do GNOME, Quickshell ou o atalho de quem usa niri/KDE/X11) só dispara este binário.

mod anotacao;
mod captura;
mod estilo;
mod geometria;
mod ia;
mod icones;
mod opcoes;
mod saida;
mod tempo;
#[cfg(test)]
mod testes_i18n;
mod ui;

rust_i18n::i18n!("../clippit-core/locales", fallback = "en");

use anyhow::{anyhow, Result};
use clippit_core::{set_language, Config};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "com.clippit.Captura";

thread_local! {
    /// A captura em andamento (ou a última, enquanto a imagem copiada ainda depende de nós).
    static SESSAO: RefCell<Option<Rc<ui::Sessao>>> = const { RefCell::new(None) };
    /// Código de saída do processo quando algo deu errado antes de existir uma sessão.
    static ERRO_ANTES_DA_SESSAO: Cell<bool> = const { Cell::new(false) };
}

fn main() -> glib::ExitCode {
    tempo::iniciar();
    tempo::marcar("processo iniciado");
    let opcoes = match opcoes::analisar(std::env::args().skip(1)) {
        Ok(opcoes::Comando::Executar(opcoes)) => opcoes,
        Ok(opcoes::Comando::Ajuda) => {
            print!("{}", opcoes::AJUDA);
            return glib::ExitCode::SUCCESS;
        }
        Ok(opcoes::Comando::Versao) => {
            println!("clippit-captura {}", env!("CARGO_PKG_VERSION"));
            return glib::ExitCode::SUCCESS;
        }
        Err(erro) => {
            eprintln!("clippit-captura: {erro}\n\n{}", opcoes::AJUDA);
            return glib::ExitCode::from(2);
        }
    };

    // Com `--imagem` (testes) cada execução é independente; no uso normal um segundo Alt+P fecha o primeiro.
    let flags = if opcoes.imagens.is_empty() {
        gio::ApplicationFlags::empty()
    } else {
        gio::ApplicationFlags::NON_UNIQUE
    };
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
        .build();
    app.connect_activate(move |app| ativar(app, &opcoes));

    // Os argumentos são nossos; o GApplication não precisa vê-los.
    let saida = app.run_with_args::<&str>(&[]);
    let da_sessao = SESSAO.with(|s| s.borrow().as_ref().map(|s| s.codigo_saida()));
    match (da_sessao, ERRO_ANTES_DA_SESSAO.with(Cell::get)) {
        (Some(codigo), _) if codigo != 0 => glib::ExitCode::from(i32::from(codigo)),
        (_, true) => glib::ExitCode::from(1),
        _ => saida,
    }
}

fn ativar(app: &gtk::Application, opcoes: &opcoes::Opcoes) {
    tempo::marcar("GTK pronto, programa ativado");
    // Alt+P de novo com a captura aberta: fecha.
    if let Some(atual) = SESSAO.with(|s| s.borrow().clone()) {
        if atual.ativa() {
            atual.fechar();
            return;
        }
    }

    let config = Config::load().unwrap_or_default();
    set_language(&config.ui.language);
    estilo::instalar();
    // Sobras de uma captura que morreu no meio de uma ação de IA.
    captura::PastaTemp::limpar_antigas(Duration::from_secs(3600));
    tempo::marcar("configuração e estilo prontos");

    match iniciar(app, &config, opcoes) {
        Ok(sessao) => {
            SESSAO.with(|s| *s.borrow_mut() = Some(sessao.clone()));
            sessao.mostrar();
            if let Some(arquivo) = &opcoes.anotacoes {
                if let Err(erro) = sessao.carregar_anotacoes(arquivo) {
                    eprintln!("clippit-captura: {erro:#}");
                    sessao.falhar();
                    return;
                }
            }
            if let Some(area) = opcoes.selecao {
                sessao.pre_selecionar(area, opcoes.saida.clone());
            }
            if let Some(ms) = opcoes.fechar_em_ms {
                sessao.fechar_depois(ms);
            }
        }
        Err(erro) => {
            eprintln!("clippit-captura: {erro:#}");
            ERRO_ANTES_DA_SESSAO.with(|e| e.set(true));
            mostrar_erro(app, &format!("{erro:#}"));
        }
    }
}

fn iniciar(
    app: &gtk::Application,
    config: &Config,
    opcoes: &opcoes::Opcoes,
) -> Result<Rc<ui::Sessao>> {
    let (entradas, modo) = preparar(opcoes)?;
    tempo::marcar("imagens da tela prontas");
    let sessao = ui::Sessao::nova(app, config.captura.clone(), entradas, modo)?;
    tempo::marcar("janelas construídas");
    Ok(sessao)
}

/// Os monitores do GDK com o que o backend de captura precisa saber de cada um.
fn monitores_do_display(display: &gdk::Display) -> Vec<(gdk::Monitor, captura::InfoMonitor)> {
    let lista = display.monitors();
    (0..lista.n_items())
        .filter_map(|i| lista.item(i).and_downcast::<gdk::Monitor>())
        .map(|monitor| {
            let g = monitor.geometry();
            let info = captura::InfoMonitor {
                geometria: geometria::Retangulo::novo(
                    f64::from(g.x()),
                    f64::from(g.y()),
                    f64::from(g.width()),
                    f64::from(g.height()),
                ),
                conector: monitor.connector().map(|c| c.to_string()),
            };
            (monitor, info)
        })
        .collect()
}

fn preparar(opcoes: &opcoes::Opcoes) -> Result<(Vec<ui::Entrada>, ui::Modo)> {
    if !opcoes.imagens.is_empty() {
        let quadros =
            captura::arquivo::quadros_de_arquivos(&opcoes.imagens, opcoes.escala.unwrap_or(1.0))?;
        let entradas = quadros
            .into_iter()
            .map(|quadro| ui::Entrada {
                quadro,
                monitor: None,
            })
            .collect();
        return Ok((entradas, ui::Modo::Janela));
    }

    let display = gdk::Display::default().ok_or_else(|| anyhow!("sem acesso à tela"))?;
    let monitores = monitores_do_display(&display);
    let infos: Vec<captura::InfoMonitor> = monitores.iter().map(|(_, i)| i.clone()).collect();
    let ordem = match opcoes.metodo {
        Some(metodo) => vec![metodo],
        None => captura::ordem_de_metodos(&captura::Ambiente::detectar(
            captura::gnome::extensao_presente(),
        )),
    };
    tempo::marcar("ambiente detectado");
    let (metodo, quadros) = captura::capturar(&infos, &ordem)?;
    tempo::marcar(&format!("método {}", metodo.nome()));
    let entradas = quadros
        .into_iter()
        .zip(monitores)
        .map(|(quadro, (monitor, _))| ui::Entrada {
            quadro,
            monitor: Some(monitor),
        })
        .collect();
    Ok((entradas, ui::Modo::TelaCheia))
}

/// Quando nem a captura funcionou, o usuário precisa saber por quê: uma janela de aviso, não só o stderr.
fn mostrar_erro(app: &gtk::Application, detalhe: &str) {
    // O aplicativo só fica vivo enquanto a janela de aviso existir.
    let guarda = RefCell::new(Some(app.hold()));
    let dialogo = gtk::MessageDialog::builder()
        .message_type(gtk::MessageType::Error)
        .text(t!("captura.erro_captura_titulo").into_owned())
        .secondary_text(detalhe)
        .build();
    dialogo.add_button(&t!("captura.ok"), gtk::ResponseType::Ok);
    // Tanto o botão quanto o X da janela chegam aqui; o aplicativo larga a janela e pode sair.
    dialogo.connect_response(move |dialogo, _| {
        dialogo.close();
        guarda.borrow_mut().take();
    });
    dialogo.present();
    // Se ninguém responder em um minuto, não deixa o processo preso.
    let app = app.clone();
    glib::timeout_add_local_once(Duration::from_secs(60), move || app.quit());
}
