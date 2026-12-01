//! Página Privacidade: retenção, pausa, apps ignorados e ações no histórico.

use adw::prelude::*;
use chrono::{Duration, Utc};
use clippit_core::privacy::{
    apagar_vetores_historico, captura_pausada_ativa, captura_pausada_path, default_ignored_apps,
    escrever_pausa_ate, escrever_pausa_indefinida, ids_fixados_no_banco, remover_pausa,
};
use clippit_core::{t, Config, HistoryManager};
use gtk::prelude::*;
use libadwaita as adw;

use super::kit::dialogos;
use super::kit::linhas::{grupo, linha_acao, linha_liga_config, linha_link, linha_numero, Estilo};
use super::kit::{ajustes, Destino, Pagina};

fn db_path() -> std::path::PathBuf {
    let mut db = dirs::data_local_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    db.push("clippit");
    db.push("history.db");
    db
}

fn historico() -> Option<HistoryManager> {
    let cfg = Config::load().unwrap_or_default();
    HistoryManager::new(db_path(), cfg.general.max_history_items).ok()
}

/// Texto do estado da pausa; "Retomar" só vale (e só fica azul) enquanto a captura está pausada.
fn atualizar_status_pausa(label: &gtk::Label, retomar: &gtk::Button) {
    let pausada = captura_pausada_ativa();
    retomar.set_sensitive(pausada);
    if !pausada {
        label.set_text(&t!("privacy.pause_inactive"));
        return;
    }
    let path = captura_pausada_path();
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        label.set_text(&t!("privacy.pause_until_resume"));
    } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(ate) = v.get("ate_ms").and_then(|x| x.as_i64()) {
            match chrono::DateTime::from_timestamp_millis(ate) {
                Some(quando) => {
                    let hora = quando
                        .with_timezone(&chrono::Local)
                        .format("%H:%M")
                        .to_string();
                    label.set_text(&t!("privacy.pause_until_time", time = hora));
                }
                None => label.set_text(&t!("privacy.pause_active")),
            }
        } else {
            label.set_text(&t!("privacy.pause_active"));
        }
    } else {
        label.set_text(&t!("privacy.pause_active"));
    }
}

/// Os dois recursos que têm tela própria e abrem por cima desta: o cofre e as regras de cópia.
fn mais_protecao() -> adw::PreferencesGroup {
    let g = grupo(&t!("dash.privacidade.mais_titulo"), None);
    g.add(&linha_link(
        &t!("dash.nav.cofre"),
        &t!("dash.privacidade.cofre_desc"),
        Destino::PrivacidadeCofre,
    ));
    g.add(&linha_link(
        &t!("dash.nav.regras"),
        &t!("dash.privacidade.regras_desc"),
        Destino::PrivacidadeRegras,
    ));
    g
}

pub fn create_page() -> gtk::Widget {
    let config = Config::load().unwrap_or_default();
    let mut pagina = Pagina::nova().com(&mais_protecao());

    let protecao = adw::PreferencesGroup::new();
    protecao.set_title(&t!("privacy.title"));
    protecao.set_description(Some(&t!("privacy.description")));
    protecao.add(&linha_liga_config(
        &t!("privacy.ignore_sensitive"),
        &t!("privacy.ignore_sensitive_desc"),
        config.privacy.ignore_sensitive_apps,
        |c, v| c.privacy.ignore_sensitive_apps = v,
    ));
    protecao.add(&linha_liga_config(
        &t!("privacy.detect_secrets"),
        &t!("privacy.detect_secrets_desc"),
        config.privacy.detect_secrets,
        |c, v| c.privacy.detect_secrets = v,
    ));
    protecao.add(&linha_liga_config(
        &t!("privacy.store_source_title"),
        &t!("privacy.store_source_title_desc"),
        config.history.store_source_title,
        |c, v| c.history.store_source_title = v,
    ));
    protecao.add(&linha_liga_config(
        &t!("privacy.store_html"),
        &t!("privacy.store_html_desc"),
        config.history.store_html,
        |c, v| c.history.store_html = v,
    ));
    pagina = pagina.com(&protecao);

    let retencao = adw::PreferencesGroup::new();
    retencao.set_title(&t!("privacy.retention_title"));
    retencao.add(&linha_liga_config(
        &t!("privacy.clear_on_exit"),
        &t!("privacy.clear_on_exit_desc"),
        config.privacy.clear_on_exit,
        |c, v| c.privacy.clear_on_exit = v,
    ));
    retencao.add(&linha_numero(
        &t!("privacy.auto_delete_days"),
        &t!("privacy.auto_delete_days_desc"),
        0.0,
        3650.0,
        1.0,
        config.privacy.auto_delete_days as f64,
        |v| {
            ajustes::salvar_config(|c| c.privacy.auto_delete_days = v as u32);
        },
    ));
    pagina = pagina.com(&retencao);

    let apps = adw::PreferencesGroup::new();
    apps.set_title(&t!("privacy.ignored_apps"));
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");

    fn preencher_apps_ignorados(list: &gtk::ListBox) {
        while let Some(row) = list.row_at_index(0) {
            list.remove(&row);
        }
        let cfg = Config::load().unwrap_or_default();
        for app in &cfg.privacy.ignored_apps {
            let row = adw::ActionRow::new();
            row.set_title(app);
            let rm = gtk::Button::from_icon_name("list-remove-symbolic");
            rm.set_valign(gtk::Align::Center);
            rm.add_css_class("flat");
            let name = app.clone();
            let list_ref = list.clone();
            rm.connect_clicked(move |_| {
                ajustes::salvar_config(|c| c.privacy.ignored_apps.retain(|a| a != &name));
                preencher_apps_ignorados(&list_ref);
            });
            row.add_suffix(&rm);
            row.set_activatable_widget(Some(&rm));
            list.append(&row);
        }
    }
    preencher_apps_ignorados(&list);

    let add_row = adw::ActionRow::new();
    add_row.set_title(&t!("privacy.add_app"));
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(&t!("privacy.add_app_hint")));
    entry.set_width_request(200);
    let add_btn = gtk::Button::with_label(&t!("privacy.add"));
    add_btn.connect_clicked({
        let entry = entry.clone();
        let list_ref = list.clone();
        move |_| {
            let t = entry.text().trim().to_string();
            if t.is_empty() {
                return;
            }
            ajustes::salvar_config(|c| {
                if !c.privacy.ignored_apps.iter().any(|a| a == &t) {
                    c.privacy.ignored_apps.push(t);
                }
            });
            entry.set_text("");
            preencher_apps_ignorados(&list_ref);
        }
    });
    let add_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    add_box.append(&entry);
    add_box.append(&add_btn);
    add_row.add_suffix(&add_box);
    apps.add(&add_row);

    let restore_row = adw::ActionRow::new();
    restore_row.set_title(&t!("privacy.restore_defaults"));
    let restore_btn = gtk::Button::with_label(&t!("privacy.restore_defaults"));
    let list_restore = list.clone();
    restore_btn.connect_clicked(move |_| {
        ajustes::salvar_config(|c| c.privacy.ignored_apps = default_ignored_apps());
        preencher_apps_ignorados(&list_restore);
    });
    restore_row.add_suffix(&restore_btn);
    apps.add(&restore_row);
    apps.add(&list);
    pagina = pagina.com(&apps);

    let pausa = adw::PreferencesGroup::new();
    pausa.set_title(&t!("privacy.pause_title"));
    let status = gtk::Label::new(None);
    status.add_css_class("dim-label");
    status.set_halign(gtk::Align::Start);
    status.set_margin_start(12);
    status.set_margin_bottom(8);
    pausa.add(&status);

    let b15 = gtk::Button::with_label(&t!("privacy.pause_15m"));
    let b1h = gtk::Button::with_label(&t!("privacy.pause_1h"));
    let binf = gtk::Button::with_label(&t!("privacy.pause_indefinite"));
    let bret = gtk::Button::with_label(&t!("privacy.pause_resume"));
    bret.add_css_class("suggested-action");
    atualizar_status_pausa(&status, &bret);

    // A pausa por tempo acaba sozinha (o daemon apaga o arquivo): o texto e o botão acompanham.
    let status_fraco = status.downgrade();
    let retomar_fraco = bret.downgrade();
    gtk::glib::timeout_add_seconds_local(5, move || {
        match (status_fraco.upgrade(), retomar_fraco.upgrade()) {
            (Some(label), Some(retomar)) => {
                atualizar_status_pausa(&label, &retomar);
                gtk::glib::ControlFlow::Continue
            }
            _ => gtk::glib::ControlFlow::Break,
        }
    });

    let (st, rt) = (status.clone(), bret.clone());
    b15.connect_clicked(move |_| {
        let ate = (Utc::now() + Duration::minutes(15)).timestamp_millis() as u64;
        let _ = escrever_pausa_ate(ate);
        atualizar_status_pausa(&st, &rt);
    });
    let (st, rt) = (status.clone(), bret.clone());
    b1h.connect_clicked(move |_| {
        let ate = (Utc::now() + Duration::hours(1)).timestamp_millis() as u64;
        let _ = escrever_pausa_ate(ate);
        atualizar_status_pausa(&st, &rt);
    });
    let (st, rt) = (status.clone(), bret.clone());
    binf.connect_clicked(move |_| {
        let _ = escrever_pausa_indefinida();
        atualizar_status_pausa(&st, &rt);
    });
    let (st, rt) = (status.clone(), bret.clone());
    bret.connect_clicked(move |_| {
        let _ = remover_pausa();
        atualizar_status_pausa(&st, &rt);
    });

    let btn_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    btn_box.set_margin_start(12);
    btn_box.set_margin_end(12);
    btn_box.set_margin_bottom(12);
    for b in [&b15, &b1h, &binf, &bret] {
        btn_box.append(b);
    }
    pausa.add(&btn_box);
    pagina = pagina.com(&pausa);

    let acoes = adw::PreferencesGroup::new();
    acoes.set_title(&t!("privacy.actions_title"));
    acoes.set_description(Some(&t!("privacy.pinned_kept")));

    acoes.add(&linha_acao(
        &t!("privacy.clear_last_hour"),
        &t!("privacy.pinned_kept"),
        &t!("privacy.clear_button"),
        Estilo::Perigo,
        |b| {
            dialogos::confirmar(
                b,
                &t!("privacy.clear_last_hour"),
                &t!("privacy.pinned_kept"),
                &t!("privacy.clear_button"),
                true,
                || {
                    if let Some(h) = historico() {
                        let fixados = ids_fixados_no_banco();
                        let desde = Utc::now() - Duration::hours(1);
                        match h.delete_since(desde, &fixados) {
                            Ok(n) => {
                                eprintln!("Removidos {n} itens da última hora");
                                if n > 0 {
                                    apagar_vetores_historico();
                                }
                            }
                            Err(e) => eprintln!("{e}"),
                        }
                    }
                },
            );
        },
    ));

    let corpo_limpar = format!(
        "{} {}",
        t!("privacy.clear_dialog_message"),
        t!("privacy.pinned_kept")
    );
    acoes.add(&linha_acao(
        &t!("privacy.clear_all"),
        &t!("privacy.clear_all_desc"),
        &t!("privacy.clear_button"),
        Estilo::Perigo,
        move |b| {
            dialogos::confirmar(
                b,
                &t!("privacy.clear_dialog_title"),
                &corpo_limpar,
                &t!("privacy.delete"),
                true,
                || {
                    if let Some(h) = historico() {
                        let fixados = ids_fixados_no_banco();
                        match h.clear_except(&fixados) {
                            Ok(n) => {
                                eprintln!("Histórico apagado ({n} itens)");
                                apagar_vetores_historico();
                            }
                            Err(e) => eprintln!("{e}"),
                        }
                    }
                },
            );
        },
    ));
    pagina.com(&acoes).construir()
}
