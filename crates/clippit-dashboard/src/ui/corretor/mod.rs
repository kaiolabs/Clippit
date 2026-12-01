//! Página "Corretor": o corretor de texto que aparece ao lado do campo
//! (extensão do GNOME + modelo local). As opções vão para o corretor.conf.

pub mod apps;
pub mod page;

use super::conf;
use crate::ui::kit::ajustes;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;

pub fn switch_row(
    title: &str,
    subtitle: &str,
    _icon: &str,
    key: &str,
    default: bool,
) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let sw = gtk::Switch::new();
    sw.set_active(conf::get_bool(key, default));
    sw.set_valign(gtk::Align::Center);
    let key = key.to_string();
    sw.connect_state_set(move |_, on| {
        ajustes::salvar_conf(&key, ajustes::texto_bool(on));
        gtk::glib::Propagation::Proceed
    });
    row.set_activatable_widget(Some(&sw));
    row.add_suffix(&sw);
    row
}

pub fn key_row(keys: &[&str], title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let keys_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    keys_box.set_valign(gtk::Align::Center);
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            let plus = gtk::Label::new(Some("ou"));
            plus.add_css_class("dim-label");
            keys_box.append(&plus);
        }
        let l = gtk::Label::new(Some(k));
        l.add_css_class("clip-key");
        keys_box.append(&l);
    }
    row.add_suffix(&keys_box);
    row
}
