//! Card "Contas e uso" (`--provedor-conta`).

use crate::ui::backend::corrector;
use crate::ui::ia_ref::parse_json_resposta;
use crate::ui::provedores::widgets::botao;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimiteUso {
    pub nome: String,
    pub usado_pct: Option<f64>,
    pub reinicia_em: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContaResposta {
    pub conta: String,
    pub plano: String,
    pub limites: Vec<LimiteUso>,
    pub atualizado: i64,
    pub origem: String,
    pub erro: String,
}

pub fn parse_conta(v: &Value) -> ContaResposta {
    let limites = v["limites"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|l| LimiteUso {
                    nome: l["nome"].as_str().unwrap_or("").to_string(),
                    usado_pct: l["usado_pct"].as_f64(),
                    reinicia_em: l["reinicia_em"].as_i64(),
                })
                .collect()
        })
        .unwrap_or_default();
    ContaResposta {
        conta: v["conta"].as_str().unwrap_or("").to_string(),
        plano: v["plano"].as_str().unwrap_or("").to_string(),
        limites,
        atualizado: v["atualizado"].as_i64().unwrap_or(0),
        origem: v["origem"].as_str().unwrap_or("").to_string(),
        erro: v["erro"].as_str().unwrap_or("").to_string(),
    }
}

pub fn texto_reinicia_em(reinicia_em: Option<i64>, agora: i64) -> String {
    let Some(epoch) = reinicia_em else {
        return "reinício desconhecido".into();
    };
    let falta = epoch - agora;
    if falta <= 0 {
        return "reiniciou".into();
    }
    let horas = falta / 3600;
    let minutos = (falta % 3600) / 60;
    if horas > 0 {
        format!("reinicia em {horas} h {minutos} min")
    } else {
        format!("reinicia em {minutos} min")
    }
}

pub fn classe_barra(usado_pct: Option<f64>) -> &'static str {
    match usado_pct {
        None => "low",
        Some(p) if p >= 80.0 => "high",
        _ => "normal",
    }
}

pub fn texto_atualizado(origem: &str, atualizado: i64, agora: i64) -> String {
    if origem == "último pedido" && atualizado > 0 {
        let min = ((agora - atualizado).max(0)) / 60;
        format!("Dado do último uso · há {min} min")
    } else {
        String::new()
    }
}

pub fn texto_sem_comando() -> &'static str {
    "Esta versão do programa não informa o uso."
}

fn agora_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs() as i64
}

fn ids_logados(dados: &Value) -> Vec<(String, String)> {
    dados["provedores"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            if p["cli"]["logado"].as_bool() == Some(true) {
                let id = p["id"].as_str()?.to_string();
                let nome = p["nome"].as_str().unwrap_or(&id).to_string();
                Some((id, nome))
            } else {
                None
            }
        })
        .collect()
}

fn buscar_conta_sync(id: &str) -> ContaResposta {
    let out = std::process::Command::new(corrector())
        .arg("--provedor-conta")
        .arg(id)
        .output();
    match out {
        Ok(o) if !o.stdout.is_empty() => {
            parse_conta(&parse_json_resposta(&String::from_utf8_lossy(&o.stdout)))
        }
        Ok(_) => ContaResposta {
            erro: texto_sem_comando().into(),
            ..Default::default()
        },
        Err(_) => ContaResposta {
            erro: texto_sem_comando().into(),
            ..Default::default()
        },
    }
}

fn adicionar_linhas(exp: &adw::ExpanderRow, conta: &ContaResposta, agora: i64) {
    if !conta.erro.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title(&conta.erro);
        row.add_css_class("warning");
        exp.add_row(&row);
        return;
    }
    if conta.limites.is_empty() && conta.conta.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title(texto_sem_comando());
        exp.add_row(&row);
        return;
    }
    for lim in &conta.limites {
        let row = adw::ActionRow::new();
        row.set_title(&lim.nome);
        let pct = match lim.usado_pct {
            None => "uso não informado".into(),
            Some(p) => format!("{p:.0}%"),
        };
        row.set_subtitle(&format!(
            "{} — {}",
            pct,
            texto_reinicia_em(lim.reinicia_em, agora)
        ));
        let bar = gtk::LevelBar::for_interval(0.0, 1.0);
        if let Some(p) = lim.usado_pct {
            bar.set_value((p / 100.0).clamp(0.0, 1.0));
        }
        bar.add_css_class(classe_barra(lim.usado_pct));
        row.add_suffix(&bar);
        exp.add_row(&row);
    }
}

#[allow(clippy::type_complexity)]
pub fn construir(atualizar_provedores: Rc<dyn Fn(Rc<dyn Fn(Value)>)>) -> adw::PreferencesGroup {
    let grupo = adw::PreferencesGroup::new();
    grupo.set_title("Contas e uso");

    let repintar = {
        let grupo = grupo.clone();
        Rc::new(move || {
            while let Some(c) = grupo.last_child() {
                grupo.remove(&c);
            }
            let carregando = adw::ActionRow::new();
            carregando.set_title("Carregando…");
            grupo.add(&carregando);
            atualizar_provedores(Rc::new({
                let grupo = grupo.clone();
                move |dados| {
                    gtk::glib::idle_add_local_once({
                        let grupo = grupo.clone();
                        move || {
                            while let Some(c) = grupo.last_child() {
                                grupo.remove(&c);
                            }
                            let agora = agora_epoch();
                            let contas = ids_logados(&dados);
                            if contas.is_empty() {
                                let row = adw::ActionRow::new();
                                row.set_title("Nenhuma conta de assinatura conectada.");
                                grupo.add(&row);
                                return;
                            }
                            for (id, nome) in contas {
                                let exp = adw::ExpanderRow::new();
                                exp.set_title(&nome);
                                let conta = buscar_conta_sync(&id);
                                let mut sub = conta.conta.clone();
                                if !conta.plano.is_empty() {
                                    if !sub.is_empty() {
                                        sub.push_str(" · ");
                                    }
                                    sub.push_str(&format!("Plano {}", conta.plano));
                                }
                                let extra =
                                    texto_atualizado(&conta.origem, conta.atualizado, agora);
                                if !extra.is_empty() {
                                    if !sub.is_empty() {
                                        sub.push_str(" — ");
                                    }
                                    sub.push_str(&extra);
                                }
                                let sub_final = if sub.is_empty() {
                                    "Conta conectada".to_string()
                                } else {
                                    sub
                                };
                                exp.set_subtitle(&sub_final);
                                adicionar_linhas(&exp, &conta, agora);
                                let btn = botao("Atualizar");
                                btn.set_icon_name("view-refresh-symbolic");
                                let row_btn = adw::ActionRow::new();
                                row_btn.add_suffix(&btn);
                                exp.add_row(&row_btn);
                                btn.connect_clicked({
                                    let exp = exp.clone();
                                    let id = id.clone();
                                    let nome = nome.clone();
                                    move |_| {
                                        while let Some(r) = exp.last_child() {
                                            exp.remove(&r);
                                        }
                                        exp.set_title(&nome);
                                        exp.set_subtitle("Atualizando…");
                                        let conta = buscar_conta_sync(&id);
                                        exp.set_subtitle("Conta conectada");
                                        adicionar_linhas(&exp, &conta, agora_epoch());
                                    }
                                });
                                grupo.add(&exp);
                            }
                        }
                    });
                }
            }));
        })
    };

    grupo.connect_map({
        let repintar = repintar.clone();
        move |_| repintar()
    });
    grupo
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_conta_campos_ausentes() {
        let c = parse_conta(&json!({}));
        assert!(c.limites.is_empty());
        assert!(c.limites.is_empty());
    }

    #[test]
    fn reinicia_em_texto() {
        let agora = 1_000_000i64;
        assert_eq!(texto_reinicia_em(Some(agora - 10), agora), "reiniciou");
        assert_eq!(
            texto_reinicia_em(Some(agora + 130 * 60), agora),
            "reinicia em 2 h 10 min"
        );
    }

    #[test]
    fn cor_barra_acima_de_80() {
        assert_eq!(classe_barra(Some(81.0)), "high");
        assert_eq!(classe_barra(None), "low");
    }
}
