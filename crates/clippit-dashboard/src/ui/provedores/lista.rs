//! Uma linha expansível por provedor: estado, chave, teste, OAuth, escolha de modelos e remoção.

use super::chave::salvar_chave;
use super::grupo::GrupoDinamico;
use super::seletor::escolher_modelo_nuvem;
use super::AtualizarLista;
use crate::ui::backend::{run_async, stream};
use crate::ui::ia_ref::{parse_json_resposta, selo_localidade, subtitulo_estado_provedor};
use crate::ui::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::rc::Rc;

pub(super) fn preencher_provedores(grupo: &GrupoDinamico, dados: &Value, refresh: AtualizarLista) {
    for p in dados["provedores"].as_array().into_iter().flatten() {
        let exp = adw::ExpanderRow::new();
        let nome = p["nome"]
            .as_str()
            .unwrap_or(p["id"].as_str().unwrap_or("Provedor"));
        exp.set_title(nome);
        let mut sub = subtitulo_estado_provedor(p);
        if p["experimental"].as_bool() == Some(true) {
            sub.push_str(" · Experimental");
        }
        sub.push_str(&format!(" · {}", selo_localidade(p)));
        exp.set_subtitle(&sub);
        exp.add_action(&style::seta_expansor(&exp));

        if let Some(desc) = p["descricao"].as_str() {
            if !desc.is_empty() {
                let d = adw::ActionRow::new();
                d.set_title("Sobre");
                d.set_subtitle(desc);
                exp.add_row(&d);
            }
        }
        if let Some(av) = p["aviso"].as_str() {
            if !av.is_empty() {
                let a = adw::ActionRow::new();
                a.set_title("Aviso");
                a.set_subtitle(av);
                exp.add_row(&a);
            }
        }

        let id = p["id"].as_str().unwrap_or("").to_string();
        let cli = p.get("cli").is_some_and(|c| !c.is_null());

        if cli {
            let inst = adw::ActionRow::new();
            inst.set_title("Instalado");
            inst.set_subtitle(if p["cli"]["instalado"].as_bool() == Some(true) {
                "sim"
            } else {
                "não"
            });
            exp.add_row(&inst);
            let log = adw::ActionRow::new();
            log.set_title("Login");
            log.set_subtitle(if p["cli"]["logado"].as_bool() == Some(true) {
                "sim"
            } else {
                "não"
            });
            exp.add_row(&log);
        } else if p["precisa_chave"].as_bool() == Some(true) {
            let chave = adw::PasswordEntryRow::new();
            chave.set_title("Chave de API");
            chave.set_show_apply_button(true);
            let pid = id.clone();
            let refresh2 = refresh.clone();
            chave.connect_apply(move |row| {
                let texto = row.text().to_string();
                if texto.is_empty() {
                    return;
                }
                salvar_chave(row, &pid, &texto, false, refresh2.clone());
                row.set_text("");
            });
            exp.add_row(&chave);

            let test_row = adw::ActionRow::new();
            test_row.set_title("Testar conexão");
            let test_btn = gtk::Button::with_label("Testar");
            test_btn.add_css_class("clip-btn");
            test_btn.set_valign(gtk::Align::Center);
            let pid = id.clone();
            let test_row2 = test_row.clone();
            test_btn.connect_clicked(move |_| {
                test_row2.set_subtitle("Testando…");
                let test_row3 = test_row2.clone();
                run_async(&["--provedor-testar", &pid], move |out| {
                    let v = parse_json_resposta(&out);
                    let msg = v["mensagem"]
                        .as_str()
                        .or_else(|| v["erro"].as_str())
                        .unwrap_or("Sem resposta");
                    test_row3.set_subtitle(msg);
                });
            });
            test_row.add_suffix(&test_btn);
            exp.add_row(&test_row);

            let rm = adw::ActionRow::new();
            rm.set_title("Remover chave");
            let rm_btn = gtk::Button::with_label("Remover");
            rm_btn.add_css_class("clip-btn");
            let pid = id.clone();
            let refresh2 = refresh.clone();
            rm_btn.connect_clicked(move |_| {
                let r = refresh2.clone();
                run_async(&["--chave-apagar", &pid], move |_| r());
            });
            rm.add_suffix(&rm_btn);
            exp.add_row(&rm);

            if let Some(url) = p["chave_url"].as_str() {
                if !url.is_empty() {
                    let link = adw::ActionRow::new();
                    link.set_title("Criar chave");
                    let lb = gtk::LinkButton::with_label(url, "Abrir no navegador");
                    lb.set_valign(gtk::Align::Center);
                    link.add_suffix(&lb);
                    exp.add_row(&link);
                }
            }
        }

        if p["oauth"].as_bool() == Some(true) {
            let oauth_row = adw::ActionRow::new();
            oauth_row.set_title(&format!("Entrar com {}", nome));
            let ob = gtk::Button::with_label("Entrar");
            ob.add_css_class("clip-btn");
            let pid = id.clone();
            let refresh2 = refresh.clone();
            let oauth_row2 = oauth_row.clone();
            let codigo_row = adw::EntryRow::new();
            codigo_row.set_title("Cole o código da página");
            codigo_row.set_visible(false);
            exp.add_row(&codigo_row);
            let pid_codigo = id.clone();
            let refresh_codigo = refresh.clone();
            codigo_row.connect_apply(move |row| {
                let codigo = row.text().to_string();
                if codigo.is_empty() {
                    return;
                }
                let r = refresh_codigo.clone();
                stream(
                    &["--provedor-entrar", &pid_codigo, "--codigo", &codigo],
                    |_| {},
                    move |_| r(),
                );
            });
            ob.connect_clicked(move |_| {
                oauth_row2.set_subtitle("Conectando…");
                let refs = ["--provedor-entrar", pid.as_str()];
                let (oauth_row3, codigo_row2, refresh3) =
                    (oauth_row2.clone(), codigo_row.clone(), refresh2.clone());
                stream(
                    refs.as_slice(),
                    move |line| {
                        let v = parse_json_resposta(line);
                        match v["estado"].as_str() {
                            Some("navegador") => {
                                if let Some(url) = v["url"].as_str() {
                                    oauth_row3.set_subtitle(&format!("Abra: {url}"));
                                }
                            }
                            Some("aguardando") => {
                                oauth_row3.set_subtitle("Aguardando no navegador…")
                            }
                            Some("colar_codigo") => {
                                codigo_row2.set_visible(true);
                                if let Some(url) = v["url"].as_str() {
                                    oauth_row3.set_subtitle(&format!("Cole o código de: {url}"));
                                }
                            }
                            Some("ok") => {
                                oauth_row3.set_subtitle("Pronto");
                                refresh3();
                            }
                            Some("erro") => {
                                oauth_row3.set_subtitle(v["erro"].as_str().unwrap_or("Erro"));
                            }
                            _ => {}
                        }
                    },
                    |_| {},
                );
            });
            oauth_row.add_suffix(&ob);
            exp.add_row(&oauth_row);
        }

        let rapido = p["capacidades"]["rapido"].as_bool() != Some(false);
        let exige_nuvem = p["nuvem"].as_bool() != Some(false);
        let esc = adw::ActionRow::new();
        esc.set_title("Escolher modelos…");
        let esc_btn = gtk::Button::with_label("Abrir");
        esc_btn.add_css_class("clip-btn");
        let pid = id.clone();
        esc_btn.connect_clicked(move |b| {
            let parent = b.root().and_downcast::<gtk::Window>();
            escolher_modelo_nuvem(
                parent,
                Some(&pid),
                None,
                rapido,
                exige_nuvem,
                Rc::new(|_| {}),
            );
        });
        esc.add_suffix(&esc_btn);
        exp.add_row(&esc);

        if p["personalizado"].as_bool() == Some(true) {
            let rem = adw::ActionRow::new();
            rem.set_title("Remover provedor");
            let rb = gtk::Button::with_label("Remover");
            rb.add_css_class("destructive-action");
            let pid = id.clone();
            let refresh2 = refresh.clone();
            rb.connect_clicked(move |_| {
                let r = refresh2.clone();
                run_async(&["--provedor-remover", &pid], move |_| r());
            });
            rem.add_suffix(&rb);
            exp.add_row(&rem);
        }

        grupo.adicionar(&exp);
    }
    for av in dados["avisos"].as_array().into_iter().flatten() {
        if let Some(t) = av.as_str() {
            let row = adw::ActionRow::new();
            row.set_title("Aviso");
            row.set_subtitle(t);
            grupo.adicionar(&row);
        }
    }
}
