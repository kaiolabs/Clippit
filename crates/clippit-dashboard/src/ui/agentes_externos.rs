//! Página Agentes externos: MCP somente leitura para Claude Code, Cursor, Codex.

use super::conf;
use adw::prelude::*;
use clippit_core::tools;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

fn switch_conf(key: &'static str, default: bool) -> gtk::Switch {
    let sw = gtk::Switch::new();
    sw.set_active(conf::get_bool(key, default));
    sw.set_valign(gtk::Align::Center);
    sw.connect_active_notify(move |s| {
        conf::set(key, if s.is_active() { "true" } else { "false" });
    });
    sw
}

fn row_switch(title: &str, subtitle: &str, key: &'static str, default: bool) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let sw = switch_conf(key, default);
    row.add_suffix(&sw);
    row.set_activatable_widget(Some(&sw));
    row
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
    g_geral.add(&row_switch(
        &t!("mcp_extern.master"),
        &t!("mcp_extern.master_desc"),
        "mcp_externo",
        false,
    ));
    page.add(&g_geral);

    let g_cat = adw::PreferencesGroup::new();
    g_cat.set_title(&t!("mcp_extern.group_categories"));
    g_cat.add(&row_switch(
        &t!("mcp_extern.historico"),
        &t!("mcp_extern.historico_desc"),
        "mcp_externo_historico",
        true,
    ));
    g_cat.add(&row_switch(
        &t!("mcp_extern.documentos"),
        &t!("mcp_extern.documentos_desc"),
        "mcp_externo_documentos",
        true,
    ));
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
    btn_test.connect_clicked(move |_| {
        let exe = tools::tool("clippit-mcp");
        let output = std::process::Command::new(exe).arg("--testar").output();
        let label = resultado_rc.borrow();
        match output {
            Ok(o) => {
                let txt = String::from_utf8_lossy(&o.stdout);
                let mut linha = txt.to_string();
                if !o.stderr.is_empty() {
                    linha.push_str(&String::from_utf8_lossy(&o.stderr));
                }
                if linha.trim().is_empty() {
                    linha = t!("mcp_extern.test_empty").to_string();
                }
                label.set_text(&linha);
            }
            Err(e) => label.set_text(&format!("{}: {}", t!("mcp_extern.test_fail"), e)),
        }
    });
    g_test.add(&btn_test);
    g_test.add(&resultado);
    page.add(&g_test);

    page.upcast()
}
