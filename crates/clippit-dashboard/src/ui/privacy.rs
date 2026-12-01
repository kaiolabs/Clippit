//! Página Privacidade: retenção, pausa, apps ignorados e ações no histórico.

use adw::prelude::*;
use chrono::{Duration, Utc};
use clippit_core::privacy::{
    apagar_vetores_historico, captura_pausada_ativa, captura_pausada_path, default_ignored_apps,
    escrever_pausa_ate, escrever_pausa_indefinida, ids_fixados_no_banco, remover_pausa,
};
use clippit_core::{Config, HistoryManager};
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

use super::kit::dialogos;
use super::kit::linhas::{
    botao, grupo, linha_acao, linha_info, linha_liga_config, linha_link, linha_numero, linha_texto,
    Estilo,
};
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

fn texto_pausa() -> String {
    if !captura_pausada_ativa() {
        return t!("dash.privacidade.pausa_inativa").into_owned();
    }
    let path = captura_pausada_path();
    let raw = std::fs::read_to_string(path).unwrap_or_default();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return t!("dash.privacidade.pausa_ate_retomar").into_owned();
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(ate) = v.get("ate_ms").and_then(|x| x.as_i64()) {
            if let Some(quando) = chrono::DateTime::from_timestamp_millis(ate) {
                let hora = quando
                    .with_timezone(&chrono::Local)
                    .format("%H:%M")
                    .to_string();
                return t!("dash.privacidade.pausa_ate_hora", time = hora).into_owned();
            }
        }
    }
    t!("dash.privacidade.pausa_ativa").into_owned()
}

fn atualizar_status_pausa(linha: &adw::ActionRow, botao_retomar: &gtk::Button) {
    let pausada = captura_pausada_ativa();
    botao_retomar.set_sensitive(pausada);
    linha.set_subtitle(&texto_pausa());
}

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

fn preencher_lista_apps(lista: &gtk::ListBox) {
    while let Some(row) = lista.row_at_index(0) {
        lista.remove(&row);
    }
    let cfg = Config::load().unwrap_or_default();
    for app in &cfg.privacy.ignored_apps {
        let row = adw::ActionRow::new();
        row.set_title(app);
        let rm = gtk::Button::from_icon_name("list-remove-symbolic");
        rm.set_valign(gtk::Align::Center);
        rm.add_css_class("flat");
        let rotulo = t!("dash.privacidade.apps_remover_rotulo", nome = app);
        rm.set_tooltip_text(Some(&rotulo));
        let name = app.clone();
        let lista_ref = lista.clone();
        rm.connect_clicked(move |_| {
            ajustes::salvar_config(|c| c.privacy.ignored_apps.retain(|a| a != &name));
            preencher_lista_apps(&lista_ref);
        });
        row.add_suffix(&rm);
        row.set_activatable_widget(Some(&rm));
        lista.append(&row);
    }
}

fn grupo_apps_ignorados() -> adw::PreferencesGroup {
    let apps = grupo(
        &t!("dash.privacidade.apps_titulo"),
        Some(&t!("dash.privacidade.apps_desc")),
    );

    let lista = gtk::ListBox::new();
    lista.set_selection_mode(gtk::SelectionMode::None);
    lista.add_css_class("boxed-list");
    preencher_lista_apps(&lista);

    let lista_ref = lista.clone();
    let entrada = linha_texto(
        &t!("dash.privacidade.apps_adicionar_titulo"),
        "",
        move |texto| {
            let nome = texto.trim();
            if nome.is_empty() {
                return;
            }
            ajustes::salvar_config(|c| {
                if !c.privacy.ignored_apps.iter().any(|a| a == nome) {
                    c.privacy.ignored_apps.push(nome.to_string());
                }
            });
            preencher_lista_apps(&lista_ref);
        },
    );
    apps.add(&entrada);
    apps.add(&lista);
    apps.add(&linha_acao(
        &t!("dash.privacidade.apps_restaurar_titulo"),
        &t!("dash.privacidade.apps_restaurar_desc"),
        &t!("dash.privacidade.apps_restaurar_botao"),
        Estilo::Normal,
        {
            let lista_ref = lista.clone();
            move |_| {
                ajustes::salvar_config(|c| c.privacy.ignored_apps = default_ignored_apps());
                preencher_lista_apps(&lista_ref);
            }
        },
    ));
    apps
}

fn grupo_pausa() -> adw::PreferencesGroup {
    let pausa = grupo(
        &t!("dash.privacidade.pausa_titulo"),
        Some(&t!("dash.privacidade.pausa_desc")),
    );
    let status = linha_info(
        &t!("dash.privacidade.pausa_estado_titulo"),
        &t!("dash.privacidade.pausa_inativa"),
    );
    pausa.add(&status);

    let linha_retomar = linha_info(
        &t!("dash.privacidade.pausa_retomar_titulo"),
        &t!("dash.privacidade.pausa_retomar_desc"),
    );
    let botao_retomar = botao(
        &t!("dash.privacidade.pausa_retomar_botao"),
        Estilo::Principal,
    );
    atualizar_status_pausa(&status, &botao_retomar);

    let pausas: [(String, String, String, i64); 2] = [
        (
            t!("dash.privacidade.pausa_15m_titulo").into_owned(),
            t!("dash.privacidade.pausa_15m_desc").into_owned(),
            t!("dash.privacidade.pausa_15m_botao").into_owned(),
            15,
        ),
        (
            t!("dash.privacidade.pausa_1h_titulo").into_owned(),
            t!("dash.privacidade.pausa_1h_desc").into_owned(),
            t!("dash.privacidade.pausa_1h_botao").into_owned(),
            60,
        ),
    ];
    for (titulo, desc, rotulo, minutos) in pausas {
        let status_ref = status.clone();
        let btn = botao_retomar.clone();
        pausa.add(&linha_acao(
            &titulo,
            &desc,
            &rotulo,
            Estilo::Normal,
            move |_| {
                let ate = (Utc::now() + Duration::minutes(minutos)).timestamp_millis() as u64;
                let _ = escrever_pausa_ate(ate);
                atualizar_status_pausa(&status_ref, &btn);
            },
        ));
    }

    let status_ref = status.clone();
    let btn = botao_retomar.clone();
    pausa.add(&linha_acao(
        &t!("dash.privacidade.pausa_indef_titulo"),
        &t!("dash.privacidade.pausa_indef_desc"),
        &t!("dash.privacidade.pausa_indef_botao"),
        Estilo::Normal,
        move |_| {
            let _ = escrever_pausa_indefinida();
            atualizar_status_pausa(&status_ref, &btn);
        },
    ));

    let status_ref = status.clone();
    let botao_weak = botao_retomar.clone();
    botao_retomar.connect_clicked(move |_| {
        let _ = remover_pausa();
        atualizar_status_pausa(&status_ref, &botao_weak);
    });
    linha_retomar.add_suffix(&botao_retomar);
    pausa.add(&linha_retomar);

    let status_fraco = status.downgrade();
    let retomar_fraco = botao_retomar.downgrade();
    gtk::glib::timeout_add_seconds_local(5, move || {
        match (status_fraco.upgrade(), retomar_fraco.upgrade()) {
            (Some(linha), Some(retomar)) => {
                atualizar_status_pausa(&linha, &retomar);
                gtk::glib::ControlFlow::Continue
            }
            _ => gtk::glib::ControlFlow::Break,
        }
    });

    pausa
}

pub fn create_page() -> gtk::Widget {
    let config = Config::load().unwrap_or_default();

    let armazenamento = grupo(
        &t!("dash.privacidade.armazenamento_titulo"),
        Some(&t!("dash.privacidade.armazenamento_desc")),
    );
    armazenamento.add(&linha_liga_config(
        &t!("dash.privacidade.ignorar_sensiveis_titulo"),
        &t!("dash.privacidade.ignorar_sensiveis_desc"),
        config.privacy.ignore_sensitive_apps,
        |c, v| c.privacy.ignore_sensitive_apps = v,
    ));
    armazenamento.add(&linha_liga_config(
        &t!("dash.privacidade.detectar_segredos_titulo"),
        &t!("dash.privacidade.detectar_segredos_desc"),
        config.privacy.detect_secrets,
        |c, v| c.privacy.detect_secrets = v,
    ));
    armazenamento.add(&linha_liga_config(
        &t!("dash.privacidade.titulo_janela_titulo"),
        &t!("dash.privacidade.titulo_janela_desc"),
        config.history.store_source_title,
        |c, v| c.history.store_source_title = v,
    ));
    armazenamento.add(&linha_liga_config(
        &t!("dash.privacidade.html_titulo"),
        &t!("dash.privacidade.html_desc"),
        config.history.store_html,
        |c, v| c.history.store_html = v,
    ));

    let retencao = grupo(
        &t!("dash.privacidade.retencao_titulo"),
        Some(&t!("dash.privacidade.retencao_desc")),
    );
    retencao.add(&linha_liga_config(
        &t!("dash.privacidade.limpar_sair_titulo"),
        &t!("dash.privacidade.limpar_sair_desc"),
        config.privacy.clear_on_exit,
        |c, v| c.privacy.clear_on_exit = v,
    ));
    retencao.add(&linha_numero(
        &t!("dash.privacidade.apagar_antigos_titulo"),
        &t!("dash.privacidade.apagar_antigos_desc"),
        0.0,
        3650.0,
        1.0,
        config.privacy.auto_delete_days as f64,
        |v| ajustes::salvar_config(|c| c.privacy.auto_delete_days = v as u32),
    ));

    let acoes = grupo(
        &t!("dash.privacidade.historico_titulo"),
        Some(&t!("dash.privacidade.historico_desc")),
    );
    acoes.add(&linha_acao(
        &t!("dash.privacidade.apagar_hora_titulo"),
        &t!("dash.privacidade.apagar_hora_desc"),
        &t!("dash.privacidade.apagar_hora_botao"),
        Estilo::Perigo,
        |b| {
            dialogos::confirmar(
                b,
                &t!("dash.privacidade.apagar_hora_confirm_titulo"),
                &t!("dash.privacidade.apagar_hora_confirm_corpo"),
                &t!("dash.privacidade.apagar_hora_confirm_botao"),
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
    acoes.add(&linha_acao(
        &t!("dash.privacidade.apagar_tudo_titulo"),
        &t!("dash.privacidade.apagar_tudo_desc"),
        &t!("dash.privacidade.apagar_tudo_botao"),
        Estilo::Perigo,
        |b| {
            dialogos::confirmar(
                b,
                &t!("dash.privacidade.apagar_tudo_confirm_titulo"),
                &t!("dash.privacidade.apagar_tudo_confirm_corpo"),
                &t!("dash.privacidade.apagar_tudo_confirm_botao"),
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

    Pagina::nova()
        .com(&mais_protecao())
        .com(&armazenamento)
        .com(&retencao)
        .com(&grupo_apps_ignorados())
        .com(&grupo_pausa())
        .com(&acoes)
        .construir()
}
