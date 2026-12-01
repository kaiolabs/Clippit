//! Agentes externos: deixa o Claude Code, o Cursor ou o Codex ler partes do seu histórico com sua permissão.

use crate::ui::kit::linhas::{grupo, linha_liga_conf, nota};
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

fn grupo_conexao(home: &str) -> adw::PreferencesGroup {
    let g = grupo(&t!("dash.agentes.conectar_titulo"), None);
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
    for (rotulo, snip) in [
        ("Claude Code", claude_snip.as_str()),
        ("Cursor", &cursor_snip),
        ("Codex", &codex_snip),
    ] {
        let row = adw::ActionRow::new();
        row.set_title(rotulo);
        row.set_subtitle(snip);
        let btn = gtk::Button::with_label(&t!("mcp_extern.copy"));
        btn.set_valign(gtk::Align::Center);
        let texto = snip.to_string();
        let btn_clone = btn.clone();
        btn.connect_clicked(move |_| copiar_texto(&btn_clone, &texto));
        row.add_suffix(&btn);
        row.set_activatable_widget(Some(&btn));
        g.add(&row);
    }
    g
}

fn grupo_teste() -> adw::PreferencesGroup {
    let g = grupo(
        &t!("dash.agentes.teste_titulo"),
        Some(&t!("dash.agentes.teste_desc")),
    );
    let resultado = gtk::Label::new(None);
    resultado.set_wrap(true);
    resultado.set_xalign(0.0);
    resultado.add_css_class("monospace");
    let btn_test = gtk::Button::with_label(&t!("mcp_extern.test"));
    btn_test.add_css_class("suggested-action");
    btn_test.set_halign(gtk::Align::Start);
    let resultado_rc = Rc::new(RefCell::new(resultado.clone()));
    btn_test.connect_clicked(move |btn| {
        let exe = tools::tool("clippit-mcp");
        let label = resultado_rc.borrow().clone();
        let argv: [&std::ffi::OsStr; 2] = [exe.as_os_str(), std::ffi::OsStr::new("--testar")];
        let proc = match gtk::gio::Subprocess::newv(
            &argv,
            gtk::gio::SubprocessFlags::STDOUT_PIPE | gtk::gio::SubprocessFlags::STDERR_PIPE,
        ) {
            Ok(p) => p,
            Err(e) => {
                label.set_text(&format!("{}: {}", t!("mcp_extern.test_fail"), e));
                return;
            }
        };
        btn.set_sensitive(false);
        label.set_text(&t!("mcp_extern.test_running"));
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
                            t!("mcp_extern.test_timeout").to_string()
                        } else {
                            t!("mcp_extern.test_empty").to_string()
                        };
                    }
                    label.set_text(&linha);
                }
                Err(e) => label.set_text(&format!("{}: {}", t!("mcp_extern.test_fail"), e)),
            }
        });
    });
    g.add(&btn_test);
    g.add(&resultado);
    g
}

pub fn create_page() -> gtk::Widget {
    let home = dirs::home_dir()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_else(|| "~".into());
    let g_geral = grupo(
        &t!("mcp_extern.group_main"),
        Some(&t!("mcp_extern.group_main_desc")),
    );
    let master = linha_liga_conf(
        &t!("mcp_extern.master"),
        &t!("mcp_extern.master_desc"),
        "mcp_externo",
        false,
    );
    g_geral.add(&master);
    let g_cat = grupo(&t!("mcp_extern.group_categories"), None);
    g_cat.add(&linha_liga_conf(
        &t!("mcp_extern.historico"),
        &t!("mcp_extern.historico_desc"),
        "mcp_externo_historico",
        true,
    ));
    g_cat.add(&linha_liga_conf(
        &t!("mcp_extern.documentos"),
        &t!("mcp_extern.documentos_desc"),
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
    let g_aviso = adw::PreferencesGroup::new();
    g_aviso.add(&nota(&t!("mcp_extern.privacy_notice")));
    Pagina::nova()
        .com(&g_geral)
        .com(&g_cat)
        .com(&g_aviso)
        .com(&grupo_conexao(&home))
        .com(&grupo_teste())
        .construir()
}
