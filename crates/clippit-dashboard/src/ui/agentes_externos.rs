//! Página Agentes externos: MCP somente leitura para Claude Code, Cursor, Codex.

use super::conf;
use adw::prelude::*;
use clippit_core::tools;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

/// Quanto tempo o botão Testar espera pelo `clippit-mcp --testar` antes de encerrá-lo.
const PRAZO_TESTE_MCP_S: u32 = 20;

fn switch_conf(key: &'static str, default: bool) -> gtk::Switch {
    let sw = gtk::Switch::new();
    sw.set_active(conf::get_bool(key, default));
    sw.set_valign(gtk::Align::Center);
    sw.connect_active_notify(move |s| {
        conf::set(key, if s.is_active() { "true" } else { "false" });
    });
    sw
}

fn row_switch(
    title: &str,
    subtitle: &str,
    key: &'static str,
    default: bool,
) -> (adw::ActionRow, gtk::Switch) {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let sw = switch_conf(key, default);
    row.add_suffix(&sw);
    row.set_activatable_widget(Some(&sw));
    (row, sw)
}

fn copiar_texto(widget: &impl IsA<gtk::Widget>, texto: &str) {
    if let Some(root) = widget.root() {
        if let Some(win) = root.downcast_ref::<gtk::Window>() {
            win.clipboard().set_text(texto);
        }
    }
}

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    let home = dirs::home_dir()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_else(|| "~".into());
    let mcp_path = format!("{home}/.local/bin/clippit-mcp");

    let g_geral = adw::PreferencesGroup::new();
    g_geral.set_title(&t!("mcp_extern.group_main"));
    g_geral.set_description(Some(&t!("mcp_extern.group_main_desc")));
    let (row_master, sw_master) = row_switch(
        &t!("mcp_extern.master"),
        &t!("mcp_extern.master_desc"),
        "mcp_externo",
        false,
    );
    g_geral.add(&row_master);
    page.add(&g_geral);

    let g_cat = adw::PreferencesGroup::new();
    g_cat.set_title(&t!("mcp_extern.group_categories"));
    g_cat.add(
        &row_switch(
            &t!("mcp_extern.historico"),
            &t!("mcp_extern.historico_desc"),
            "mcp_externo_historico",
            true,
        )
        .0,
    );
    g_cat.add(
        &row_switch(
            &t!("mcp_extern.documentos"),
            &t!("mcp_extern.documentos_desc"),
            "mcp_externo_documentos",
            true,
        )
        .0,
    );
    // Com o interruptor geral desligado nada é exposto: as categorias ficam apagadas em vez de parecerem ligadas.
    g_cat.set_sensitive(sw_master.is_active());
    {
        let g_cat = g_cat.clone();
        sw_master.connect_active_notify(move |s| g_cat.set_sensitive(s.is_active()));
    }
    page.add(&g_cat);

    let g_aviso = adw::PreferencesGroup::new();
    let aviso = gtk::Label::new(Some(&t!("mcp_extern.privacy_notice")));
    aviso.set_wrap(true);
    aviso.set_xalign(0.0);
    aviso.set_margin_start(18);
    aviso.set_margin_end(18);
    aviso.add_css_class("dim-label");
    g_aviso.add(&aviso);
    page.add(&g_aviso);

    let g_conn = adw::PreferencesGroup::new();
    g_conn.set_title(&t!("mcp_extern.how_connect"));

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
        btn.connect_clicked(move |_| {
            copiar_texto(&btn_clone, &texto);
        });
        row.add_suffix(&btn);
        row.set_activatable_widget(Some(&btn));
        g_conn.add(&row);
    }
    page.add(&g_conn);

    let g_test = adw::PreferencesGroup::new();
    let resultado = gtk::Label::new(None);
    resultado.set_wrap(true);
    resultado.set_xalign(0.0);
    resultado.set_margin_start(18);
    resultado.set_margin_end(18);
    resultado.add_css_class("monospace");

    let btn_test = gtk::Button::with_label(&t!("mcp_extern.test"));
    btn_test.add_css_class("suggested-action");
    btn_test.set_halign(gtk::Align::Start);
    btn_test.set_margin_start(18);

    let resultado_rc = Rc::new(RefCell::new(resultado.clone()));
    btn_test.connect_clicked(move |btn| {
        let exe = tools::tool("clippit-mcp");
        let label = resultado_rc.borrow().clone();
        let argv: [&std::ffi::OsStr; 2] = [exe.as_os_str(), std::ffi::OsStr::new("--testar")];
        // Fora da thread da interface: um `clippit-mcp` travado não pode congelar o painel inteiro.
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
                // Se o processo já terminou, `force_exit` não faz nada.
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
    g_test.add(&btn_test);
    g_test.add(&resultado);
    page.add(&g_test);

    page.upcast()
}
