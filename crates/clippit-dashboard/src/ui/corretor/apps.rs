//! Apps ignorados: a lista na página e o seletor com os apps instalados.
//!
//! O que vai para o `corretor.conf` é o id do app (nome do `.desktop` sem a extensão, em minúsculas), o mesmo
//! que a extensão compara com o app em foco.

use crate::ui::conf;
use crate::ui::corretor_conf::{
    adicionar_app, formatar_apps_ignorados, normalizar_app_id, parse_apps_ignorados, remover_app,
};
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::linha_info;
use adw::prelude::*;
use gtk::gio;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

/// Um app instalado que dá para escolher.
#[derive(Clone)]
pub struct AppInstalado {
    pub id: String,
    pub nome: String,
    pub icone: Option<gio::Icon>,
    /// Classe da janela que o app declara (`StartupWMClass`), em minúsculas.
    pub classe: Option<String>,
}

/// Os apps que aparecem no menu do sistema, em ordem alfabética e sem repetir o id.
pub fn listar_apps() -> Vec<AppInstalado> {
    let mut apps: Vec<AppInstalado> = Vec::new();
    for info in gio::AppInfo::all() {
        if !info.should_show() {
            continue;
        }
        let Some(id) = info.id().and_then(|i| normalizar_app_id(i.as_str())) else {
            continue;
        };
        if apps.iter().any(|a| a.id == id) {
            continue;
        }
        let classe = info
            .downcast_ref::<gio::DesktopAppInfo>()
            .and_then(|d| d.startup_wm_class())
            .map(|c| c.to_lowercase());
        apps.push(AppInstalado {
            id,
            nome: info.display_name().to_string(),
            icone: info.icon(),
            classe,
        });
    }
    apps.sort_by_key(|a| a.nome.to_lowercase());
    apps
}

/// Posições dos apps que casam com o que a pessoa digitou (no nome ou no id, sem diferenciar maiúsculas).
pub fn filtrar(apps: &[(String, String)], busca: &str) -> Vec<usize> {
    let b = busca.trim().to_lowercase();
    apps.iter()
        .enumerate()
        .filter(|(_, (nome, id))| {
            b.is_empty() || nome.to_lowercase().contains(&b) || id.to_lowercase().contains(&b)
        })
        .map(|(i, _)| i)
        .collect()
}

/// O app instalado a que um id da lista se refere (pelo id ou pela classe da janela).
fn achar<'a>(apps: &'a [AppInstalado], id: &str) -> Option<&'a AppInstalado> {
    apps.iter()
        .find(|a| a.id == id)
        .or_else(|| apps.iter().find(|a| a.classe.as_deref() == Some(id)))
}

fn imagem_do_app(app: Option<&AppInstalado>) -> gtk::Image {
    let img = match app.and_then(|a| a.icone.as_ref()) {
        Some(icone) => gtk::Image::from_gicon(icone),
        None => gtk::Image::from_icon_name("application-x-executable-symbolic"),
    };
    img.set_pixel_size(32);
    img
}

fn ler() -> Vec<String> {
    parse_apps_ignorados(&conf::get("apps_ignorados").unwrap_or_default())
}

fn gravar(apps: &[String]) {
    ajustes::salvar_conf("apps_ignorados", &formatar_apps_ignorados(apps));
}

type Linhas = Rc<RefCell<Vec<adw::ActionRow>>>;

/// Refaz a lista de apps ignorados da página.
pub fn preencher(grupo: &adw::PreferencesGroup, linhas: &Linhas) {
    for r in linhas.borrow_mut().drain(..) {
        grupo.remove(&r);
    }
    let ids = ler();
    if ids.is_empty() {
        let row = linha_info(
            &t!("dash.escrita.apps.vazio_titulo"),
            &t!("dash.escrita.apps.vazio_desc"),
        );
        grupo.add(&row);
        linhas.borrow_mut().push(row);
        return;
    }
    let instalados = listar_apps();
    for id in ids {
        let app = achar(&instalados, &id);
        let row = adw::ActionRow::new();
        match app {
            Some(a) => {
                row.set_title(&gtk::glib::markup_escape_text(&a.nome));
                row.set_subtitle(&gtk::glib::markup_escape_text(&id));
            }
            None => row.set_title(&gtk::glib::markup_escape_text(&id)),
        }
        row.add_prefix(&imagem_do_app(app));
        let rm = gtk::Button::from_icon_name("user-trash-symbolic");
        rm.add_css_class("flat");
        rm.set_valign(gtk::Align::Center);
        rm.set_tooltip_text(Some(&t!("dash.escrita.apps.remover")));
        rm.update_property(&[gtk::accessible::Property::Label(&t!(
            "dash.escrita.apps.remover"
        ))]);
        rm.connect_clicked({
            let (grupo, linhas, id) = (grupo.clone(), linhas.clone(), id.clone());
            move |_| {
                gravar(&remover_app(&ler(), &id));
                preencher(&grupo, &linhas);
            }
        });
        row.add_suffix(&rm);
        grupo.add(&row);
        linhas.borrow_mut().push(row);
    }
}

/// Acrescenta um id digitado à mão.
pub fn adicionar_digitado(texto: &str) {
    gravar(&adicionar_app(&ler(), texto));
}

/// A janela com os apps instalados: tocar num app o põe na lista (ou o tira, se já está). `ao_mudar` roda a cada
/// troca, para a página refazer a lista.
pub fn escolher_app(origem: &impl IsA<gtk::Widget>, ao_mudar: Rc<dyn Fn()>) {
    let win = adw::Window::new();
    win.set_title(Some(&t!("dash.escrita.apps.seletor_titulo")));
    win.set_modal(true);
    win.set_default_size(460, 620);
    win.add_css_class("clippit-dashboard");
    if let Some(pai) = crate::ui::janela_de_cima(origem) {
        win.set_transient_for(Some(&pai));
    }

    let busca = gtk::SearchEntry::new();
    busca.set_placeholder_text(Some(&t!("dash.escrita.apps.seletor_busca")));
    busca.set_margin_start(16);
    busca.set_margin_end(16);
    busca.set_margin_top(8);
    busca.set_margin_bottom(8);

    let lista = gtk::ListBox::new();
    lista.set_selection_mode(gtk::SelectionMode::None);
    lista.add_css_class("boxed-list");
    lista.set_margin_start(16);
    lista.set_margin_end(16);
    lista.set_margin_bottom(16);

    let apps = listar_apps();
    let chaves: Rc<Vec<(String, String)>> = Rc::new(
        apps.iter()
            .map(|a| (a.nome.clone(), a.id.clone()))
            .collect(),
    );
    let visiveis: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new((0..apps.len()).collect()));
    let marcas: Rc<RefCell<Vec<gtk::Image>>> = Rc::default();

    for (i, app) in apps.iter().enumerate() {
        let row = adw::ActionRow::new();
        row.set_title(&gtk::glib::markup_escape_text(&app.nome));
        row.set_subtitle(&gtk::glib::markup_escape_text(&app.id));
        row.add_prefix(&imagem_do_app(Some(app)));
        let marca = gtk::Image::from_icon_name("object-select-symbolic");
        marca.set_opacity(if ler().contains(&app.id) { 1.0 } else { 0.0 });
        row.add_suffix(&marca);
        marcas.borrow_mut().push(marca.clone());
        row.set_activatable(true);
        let id = app.id.clone();
        row.connect_activated({
            let ao_mudar = ao_mudar.clone();
            move |_| {
                let atual = ler();
                let (novo, ligado) = if atual.contains(&id) {
                    (remover_app(&atual, &id), false)
                } else {
                    (adicionar_app(&atual, &id), true)
                };
                gravar(&novo);
                marca.set_opacity(if ligado { 1.0 } else { 0.0 });
                ao_mudar();
            }
        });
        lista.append(&row);
        let _ = i;
    }

    lista.set_filter_func({
        let visiveis = visiveis.clone();
        move |row| visiveis.borrow().contains(&(row.index() as usize))
    });
    busca.connect_search_changed({
        let (lista, visiveis, chaves) = (lista.clone(), visiveis.clone(), chaves.clone());
        move |b| {
            *visiveis.borrow_mut() = filtrar(&chaves, &b.text());
            lista.invalidate_filter();
        }
    });
    busca.connect_stop_search({
        let win = win.clone();
        move |b| {
            if b.text().is_empty() {
                win.close();
            } else {
                b.set_text("");
            }
        }
    });

    let rolagem = gtk::ScrolledWindow::new();
    rolagem.set_vexpand(true);
    rolagem.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    rolagem.set_child(Some(&lista));

    let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
    raiz.append(&adw::HeaderBar::new());
    raiz.append(&busca);
    raiz.append(&rolagem);
    win.set_content(Some(&raiz));
    win.present();
    busca.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lista() -> Vec<(String, String)> {
        vec![
            ("Terminal".into(), "org.gnome.terminal".into()),
            ("Firefox".into(), "firefox".into()),
            ("Cursor".into(), "cursor".into()),
        ]
    }

    #[test]
    fn busca_vazia_mostra_todos() {
        assert_eq!(filtrar(&lista(), "  "), [0, 1, 2]);
    }

    #[test]
    fn busca_por_nome_ou_id_sem_maiusculas() {
        assert_eq!(filtrar(&lista(), "FIRE"), [1]);
        assert_eq!(filtrar(&lista(), "gnome"), [0]);
        assert!(filtrar(&lista(), "zzz").is_empty());
    }

    #[test]
    fn acha_o_app_pelo_id_ou_pela_classe() {
        let apps = vec![AppInstalado {
            id: "code".into(),
            nome: "Code".into(),
            icone: None,
            classe: Some("visual studio code".into()),
        }];
        assert!(achar(&apps, "code").is_some());
        assert!(achar(&apps, "visual studio code").is_some());
        assert!(achar(&apps, "outro").is_none());
    }
}
