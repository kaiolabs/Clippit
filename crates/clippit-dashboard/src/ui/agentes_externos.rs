//! Agentes externos: deixa o Claude Code, o Cursor ou o Codex ler partes do seu histórico com sua permissão.

use crate::ui::kit::linhas::{grupo, linha_acao, linha_liga_conf, Estilo};
use crate::ui::kit::Pagina;
use adw::prelude::*;
use clippit_core::tools;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

const PRAZO_TESTE_MCP_S: u32 = 20;

fn copiar_texto(widget: &impl IsA<gtk::Widget>, texto: &str) {
    if let Some(root) = widget.root() {
        if let Some(win) = root.downcast_ref::<gtk::Window>() {
            win.clipboard().set_text(texto);
        }
    }
}

fn linha_comando(titulo: &str, comando: &str, g: &adw::PreferencesGroup) {
    let row = linha_acao(
        titulo,
        comando,
        &t!("dash.agentes.copiar"),
        Estilo::Normal,
        {
            let comando = comando.to_string();
            move |btn| copiar_texto(btn, &comando)
        },
    );
    row.add_css_class("clip-linha-comando");
    row.set_subtitle_lines(0);
    g.add(&row);
}

fn grupo_conexao(home: &str) -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.agentes.conectar_titulo"),
        Some(&t!("dash.agentes.conectar_desc")),
    );
    let mcp_path = format!("{home}/.local/bin/clippit-mcp");
    let claude_snip = format!("claude mcp add clippit -- {mcp_path}");
    let cursor_snip = format!(
        r#"{{
  "mcpServers": {{
    "clippit": {{
      "command": "{mcp_path}"
    }}
  }}
}}"#
    );
    let codex_snip = format!(
        r#"[mcp_servers.clippit]
command = "{mcp_path}""#
    );
    linha_comando("Claude Code", &claude_snip, &g);
    linha_comando("Cursor", &cursor_snip, &g);
    linha_comando("Codex", &codex_snip, &g);
    g
}

fn grupo_teste() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.agentes.teste_titulo"),
        Some(&t!("dash.agentes.teste_desc")),
    );
    let resultado = adw::ActionRow::new();
    resultado.set_title(&t!("dash.agentes.teste_resultado_titulo"));
    resultado.set_subtitle(&t!("dash.agentes.teste_resultado_vazio"));
    resultado.add_css_class("clip-linha-comando");
    let resultado_rc = Rc::new(RefCell::new(resultado.clone()));
    let executar = Rc::new(RefCell::new(None::<Rc<dyn Fn(&gtk::Button)>>));
    let rodar = {
        let resultado_rc = resultado_rc.clone();
        Rc::new(move |btn: &gtk::Button| {
            let exe = tools::tool("clippit-mcp");
            let label = resultado_rc.borrow().clone();
            let argv: [&std::ffi::OsStr; 2] = [exe.as_os_str(), std::ffi::OsStr::new("--testar")];
            let proc = match gtk::gio::Subprocess::newv(
                &argv,
                gtk::gio::SubprocessFlags::STDOUT_PIPE | gtk::gio::SubprocessFlags::STDERR_PIPE,
            ) {
                Ok(p) => p,
                Err(e) => {
                    label.set_subtitle(&format!("{}: {}", t!("dash.agentes.teste_falha"), e));
                    return;
                }
            };
            btn.set_sensitive(false);
            label.set_subtitle(&t!("dash.agentes.teste_rodando"));
            let encerrado_pelo_prazo = Rc::new(std::cell::Cell::new(false));
            {
                let proc = proc.clone();
                let marca = encerrado_pelo_prazo.clone();
                gtk::glib::timeout_add_seconds_local_once(PRAZO_TESTE_MCP_S, move || {
                    marca.set(true);
                    proc.force_exit();
                });
            }
            let btn = btn.clone();
            proc.communicate_utf8_async(None::<String>, gtk::gio::Cancellable::NONE, move |r| {
                btn.set_sensitive(true);
                match r {
                    Ok((stdout, stderr)) => {
                        let mut linha = stdout.map(|g| g.to_string()).unwrap_or_default();
                        if let Some(erro) = stderr {
                            linha.push_str(&erro);
                        }
                        if linha.trim().is_empty() {
                            linha = if encerrado_pelo_prazo.get() {
                                t!("dash.agentes.teste_timeout").into()
                            } else {
                                t!("dash.agentes.teste_vazio").into()
                            };
                        }
                        label.set_subtitle(&linha);
                    }
                    Err(e) => {
                        label.set_subtitle(&format!("{}: {}", t!("dash.agentes.teste_falha"), e))
                    }
                }
            });
        })
    };
    *executar.borrow_mut() = Some(rodar);
    g.add(&linha_acao(
        &t!("dash.agentes.teste_linha_titulo"),
        &t!("dash.agentes.teste_linha_desc"),
        &t!("dash.agentes.teste_botao"),
        Estilo::Principal,
        {
            let executar = executar.clone();
            move |btn| {
                if let Some(f) = executar.borrow().as_ref() {
                    f(btn);
                }
            }
        },
    ));
    g.add(&resultado);
    g
}

pub fn create_page() -> gtk::Widget {
    let home = dirs::home_dir()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_else(|| "~".into());
    let g_geral = grupo(
        &t!("dash.agentes.grupo_titulo"),
        Some(&t!("dash.agentes.grupo_desc")),
    );
    let master = linha_liga_conf(
        &t!("dash.agentes.master_titulo"),
        &t!("dash.agentes.master_desc"),
        "mcp_externo",
        false,
    );
    g_geral.add(&master);
    let g_cat = grupo(
        &t!("dash.agentes.categorias_titulo"),
        Some(&t!("dash.agentes.categorias_desc")),
    );
    g_cat.add(&linha_liga_conf(
        &t!("dash.agentes.historico_titulo"),
        &t!("dash.agentes.historico_desc"),
        "mcp_externo_historico",
        true,
    ));
    g_cat.add(&linha_liga_conf(
        &t!("dash.agentes.documentos_titulo"),
        &t!("dash.agentes.documentos_desc"),
        "mcp_externo_documentos",
        true,
    ));
    let sw_master = master
        .activatable_widget()
        .and_downcast::<gtk::Switch>()
        .expect("interruptor do MCP");
    g_cat.set_sensitive(sw_master.is_active());
    {
        let g_cat = g_cat.clone();
        sw_master.connect_active_notify(move |s| g_cat.set_sensitive(s.is_active()));
    }
    Pagina::nova()
        .com(&g_geral)
        .com(&g_cat)
        .com(&grupo_conexao(&home))
        .com(&grupo_teste())
        .construir()
}

#[cfg(test)]
pub(crate) fn montar_pagina_fixture(agentes_ligados: bool) -> gtk::Widget {
    crate::ui::kit::ajustes::salvar_conf(
        "mcp_externo",
        if agentes_ligados { "true" } else { "false" },
    );
    create_page()
}
