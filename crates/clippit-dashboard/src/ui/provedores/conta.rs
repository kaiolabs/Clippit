//! Card "Contas e uso" (`--provedor-conta`).
//!
//! A leitura da conta sobe o programa do provedor (alguns segundos): roda em segundo plano, nunca na
//! thread da janela, e cada conta aparece como "Lendo a conta…" até a resposta chegar.

use super::grupo::GrupoDinamico;
use crate::ui::backend::run_async;
use crate::ui::ia_ref::parse_json_resposta;
use crate::ui::kit::estados::linha_carregando;
use crate::ui::kit::linhas::{botao as botao_kit, grupo_com_acao, linha_acao, Estilo};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimiteUso {
    pub nome: String,
    pub usado_pct: Option<f64>,
    pub reinicia_em: Option<i64>,
    pub janela_min: Option<i64>,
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
                    janela_min: l["janela_min"].as_i64(),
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
        return t!("dash.nuvem.contas_reinicio_desconhecido").into();
    };
    let falta = epoch - agora;
    if falta <= 0 {
        return t!("dash.nuvem.contas_reiniciou").into();
    }
    let dias = falta / 86_400;
    let horas = falta / 3600;
    let minutos = (falta % 3600) / 60;
    if dias > 0 {
        let horas_dia = (falta % 86_400) / 3600;
        return t!(
            "dash.nuvem.contas_reinicia_d_h",
            dias = dias,
            horas = horas_dia
        )
        .into();
    }
    if horas > 0 {
        return t!(
            "dash.nuvem.contas_reinicia_h_min",
            horas = horas,
            minutos = minutos
        )
        .into();
    }
    t!("dash.nuvem.contas_reinicia_min", minutos = minutos).into()
}

pub fn classe_barra(usado_pct: Option<f64>) -> &'static str {
    match usado_pct {
        None => "low",
        Some(p) if p >= 80.0 => "high",
        _ => "normal",
    }
}

/// O nome curto de uma janela de limite, como nas barrinhas do Orca: 300 → "5h", 10080 → "sem", 43200 → "30d".
pub fn nome_curto(janela_min: Option<i64>, nome: &str) -> String {
    match janela_min {
        Some(10080) => t!("dash.nuvem.contas_janela_sem").into(),
        Some(m) if m > 0 && m % 1440 == 0 => format!("{}d", m / 1440),
        Some(m) if m > 0 && m % 60 == 0 => format!("{}h", m / 60),
        Some(m) if m > 0 => format!("{m}min"),
        _ => nome.to_string(),
    }
}

/// "Redefinição em 4 h 40 min" / "Redefinição em 12 dias 13 h": quando a janela que reinicia primeiro volta a zero.
pub fn texto_redefinicao(limites: &[LimiteUso], agora: i64) -> String {
    let Some(falta) = limites
        .iter()
        .filter_map(|l| l.reinicia_em)
        .map(|e| e - agora)
        .filter(|f| *f > 0)
        .min()
    else {
        return String::new();
    };
    let dias = falta / 86_400;
    let horas = (falta % 86_400) / 3600;
    let minutos = (falta % 3600) / 60;
    if dias > 0 {
        let dias_rotulo = if dias == 1 {
            t!("dash.nuvem.dia_um")
        } else {
            t!("dash.nuvem.dia_varios")
        };
        return t!(
            "dash.nuvem.contas_redefinicao_d_h",
            dias = dias,
            dias_rotulo = dias_rotulo,
            horas = horas
        )
        .into();
    }
    if falta >= 3600 {
        return t!(
            "dash.nuvem.contas_redefinicao_h_min",
            horas = horas,
            minutos = minutos
        )
        .into();
    }
    t!(
        "dash.nuvem.contas_redefinicao_min",
        minutos = minutos.max(1)
    )
    .into()
}

pub fn texto_atualizado(origem: &str, atualizado: i64, agora: i64) -> String {
    if origem == "último pedido" && atualizado > 0 {
        let min = ((agora - atualizado).max(0)) / 60;
        t!("dash.nuvem.contas_dado_recente", min = min).into()
    } else {
        String::new()
    }
}

pub fn texto_sem_comando() -> String {
    t!("dash.nuvem.contas_erro_versao").into()
}

/// A saída de `--provedor-conta` como resposta; vazia (programa que não existe, que travou) vira o aviso.
pub fn conta_de_saida(saida: &str) -> ContaResposta {
    if saida.trim().is_empty() {
        return ContaResposta {
            erro: texto_sem_comando(),
            ..Default::default()
        };
    }
    let json = parse_json_resposta(saida);
    if json.is_null() {
        return ContaResposta {
            erro: t!("dash.nuvem.contas_erro_leitura").into(),
            ..Default::default()
        };
    }
    parse_conta(&json)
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

/// A linha de uma conta, no desenho do Orca: o nome e o plano à esquerda e, à direita, uma barrinha por janela de
/// limite ("5h ▬▬ 1%", "sem ▬▬ 80%"). O quadro das barrinhas é nosso (um `gtk::Box`): refazê-lo é só esvaziá-lo.
#[derive(Clone)]
struct LinhaDaConta {
    row: adw::ActionRow,
    barras: gtk::Box,
}

impl LinhaDaConta {
    fn nova(nome: &str, id: &str) -> Self {
        let row = adw::ActionRow::new();
        row.set_title(nome);
        let barras = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        barras.set_valign(gtk::Align::Center);
        row.add_suffix(&barras);
        let btn = gtk::Button::from_icon_name("view-refresh-symbolic");
        btn.set_valign(gtk::Align::Center);
        btn.add_css_class("flat");
        btn.set_tooltip_text(Some(&t!("dash.nuvem.contas_atualizar_tooltip")));
        btn.update_property(&[gtk::accessible::Property::Label(&t!(
            "dash.nuvem.contas_atualizar_acessivel"
        ))]);
        row.add_suffix(&btn);
        let linha = Self { row, barras };
        btn.connect_clicked({
            let linha = linha.clone();
            let (id, nome) = (id.to_string(), nome.to_string());
            move |_| carregar_conta(&linha, &id, &nome)
        });
        linha
    }

    fn limpar_barras(&self) {
        while let Some(filho) = self.barras.first_child() {
            self.barras.remove(&filho);
        }
    }
}

/// Uma janela de limite: nome curto, barra, porcentagem em negrito.
fn barra_de_limite(lim: &LimiteUso, agora: i64) -> gtk::Box {
    let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    caixa.set_valign(gtk::Align::Center);
    let nome = gtk::Label::new(Some(&nome_curto(lim.janela_min, &lim.nome)));
    nome.add_css_class("dim-label");
    nome.add_css_class("caption");
    caixa.append(&nome);
    let bar = gtk::LevelBar::for_interval(0.0, 1.0);
    bar.set_size_request(70, -1);
    bar.set_valign(gtk::Align::Center);
    if let Some(p) = lim.usado_pct {
        bar.set_value((p / 100.0).clamp(0.0, 1.0));
    }
    bar.add_css_class(classe_barra(lim.usado_pct));
    caixa.append(&bar);
    let pct = gtk::Label::new(Some(&match lim.usado_pct {
        Some(p) => format!("{:.0}%", p.clamp(0.0, 100.0)),
        None => "—".into(),
    }));
    pct.add_css_class("caption-heading");
    caixa.append(&pct);
    caixa.set_tooltip_text(Some(&format!(
        "{} — {}",
        lim.nome,
        texto_reinicia_em(lim.reinicia_em, agora)
    )));
    caixa
}

/// Mostra o que `--provedor-conta` respondeu: plano e quando redefine no subtítulo, as barrinhas à direita.
fn mostrar_conta(ui: &LinhaDaConta, nome: &str, conta: &ContaResposta) {
    ui.limpar_barras();
    let agora = agora_epoch();
    ui.row.remove_css_class("warning");
    if !conta.erro.is_empty() {
        ui.row.set_title(nome);
        ui.row.set_subtitle(&conta.erro);
        ui.row.add_css_class("warning");
        return;
    }
    let titulo = if conta.plano.is_empty() {
        nome.to_string()
    } else {
        format!("{nome} · {}", conta.plano)
    };
    ui.row.set_title(&titulo);
    let mut sub = texto_redefinicao(&conta.limites, agora);
    for extra in [
        conta.conta.clone(),
        texto_atualizado(&conta.origem, conta.atualizado, agora),
    ] {
        if !extra.is_empty() {
            if !sub.is_empty() {
                sub.push_str(" · ");
            }
            sub.push_str(&extra);
        }
    }
    if sub.is_empty() {
        sub = if conta.limites.is_empty() {
            t!("dash.nuvem.contas_conectada").into()
        } else {
            t!("dash.nuvem.contas_uso_janelas").into()
        };
    }
    ui.row.set_subtitle(&sub);
    for lim in &conta.limites {
        ui.barras.append(&barra_de_limite(lim, agora));
    }
}

/// Lê a conta em segundo plano: a janela segue respondendo enquanto o programa do provedor sobe.
fn carregar_conta(ui: &LinhaDaConta, id: &str, nome: &str) {
    ui.limpar_barras();
    ui.row.remove_css_class("warning");
    ui.row.set_title(nome);
    ui.row.set_subtitle(&t!("dash.nuvem.contas_lendo"));
    let ui = ui.clone();
    let nome_s = nome.to_string();
    run_async(&["--provedor-conta", id], move |saida| {
        mostrar_conta(&ui, &nome_s, &conta_de_saida(&saida));
    });
}

#[allow(clippy::type_complexity)]
pub fn construir(atualizar_provedores: Rc<dyn Fn(Rc<dyn Fn(Value)>)>) -> adw::PreferencesGroup {
    let btn_atualizar = botao_kit(&t!("dash.nuvem.contas_atualizar"), Estilo::Normal);
    let grupo = grupo_com_acao(
        &t!("dash.nuvem.contas_titulo"),
        Some(&t!("dash.nuvem.contas_desc")),
        &btn_atualizar,
    );
    let linhas = GrupoDinamico::novo(&grupo);
    type RepintarSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
    let repintar_slot: RepintarSlot = Rc::new(RefCell::new(None));

    let repintar: Rc<dyn Fn()> = {
        let linhas = linhas.clone();
        let repintar_slot_outer = repintar_slot.clone();
        Rc::new(move || {
            linhas.limpar();
            linhas.adicionar(&linha_carregando(&t!("dash.nuvem.contas_carregando")));
            atualizar_provedores(Rc::new({
                let linhas = linhas.clone();
                let repintar_slot = repintar_slot_outer.clone();
                move |dados| {
                    linhas.limpar();
                    let contas = ids_logados(&dados);
                    if contas.is_empty() {
                        linhas.adicionar(&linha_acao(
                            &t!("dash.nuvem.contas_vazio_titulo"),
                            &t!("dash.nuvem.contas_vazio_desc"),
                            &t!("dash.nuvem.contas_conectar_acao"),
                            Estilo::Normal,
                            {
                                let repintar_slot = repintar_slot.clone();
                                move |_b| {
                                    if let Some(r) = repintar_slot.borrow().clone() {
                                        r();
                                    }
                                }
                            },
                        ));
                        return;
                    }
                    for (id, nome) in contas {
                        let linha = LinhaDaConta::nova(&nome, &id);
                        linhas.adicionar(&linha.row);
                        carregar_conta(&linha, &id, &nome);
                    }
                }
            }));
        })
    };
    *repintar_slot.borrow_mut() = Some(repintar.clone());

    {
        let repintar_btn = repintar.clone();
        btn_atualizar.connect_clicked(move |_b| repintar_btn());
    }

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
        assert!(c.conta.is_empty() && c.plano.is_empty() && c.erro.is_empty());
    }

    #[test]
    fn parse_conta_do_contrato() {
        let c = parse_conta(&json!({
            "provedor": "cli-codex",
            "logado": true,
            "conta": "k***@gmail.com",
            "plano": "Plus",
            "limites": [
                {"id": "primaria", "nome": "Janela de 5 horas", "usado_pct": 42.5, "reinicia_em": 1_000_600, "janela_min": 300},
                {"id": "secundaria", "nome": "Semana", "usado_pct": null, "reinicia_em": null, "janela_min": 10080}
            ],
            "atualizado": 1_000_000,
            "origem": "último pedido",
            "erro": ""
        }));
        assert_eq!(c.conta, "k***@gmail.com");
        assert_eq!(c.limites.len(), 2);
        assert_eq!(c.limites[0].usado_pct, Some(42.5));
        assert_eq!(c.limites[1].usado_pct, None);
        assert_eq!(c.limites[1].reinicia_em, None);
    }

    #[test]
    fn reinicia_em_texto() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            let agora = 1_000_000i64;
            assert_eq!(
                texto_reinicia_em(Some(agora - 10), agora),
                t!("dash.nuvem.contas_reiniciou")
            );
            assert_eq!(
                texto_reinicia_em(Some(agora + 130 * 60), agora),
                t!("dash.nuvem.contas_reinicia_h_min", horas = 2, minutos = 10)
            );
            assert_eq!(
                texto_reinicia_em(Some(agora + 45 * 60), agora),
                t!("dash.nuvem.contas_reinicia_min", minutos = 45)
            );
            assert_eq!(
                texto_reinicia_em(Some(agora + (5 * 24 + 23) * 3600 + 13 * 60), agora),
                t!("dash.nuvem.contas_reinicia_d_h", dias = 5, horas = 23)
            );
            assert_eq!(
                texto_reinicia_em(Some(agora + 24 * 3600), agora),
                t!("dash.nuvem.contas_reinicia_d_h", dias = 1, horas = 0)
            );
            assert_eq!(
                texto_reinicia_em(None, agora),
                t!("dash.nuvem.contas_reinicio_desconhecido")
            );
        });
    }

    #[test]
    fn cor_barra_acima_de_80() {
        assert_eq!(classe_barra(Some(81.0)), "high");
        assert_eq!(classe_barra(Some(10.0)), "normal");
        assert_eq!(classe_barra(None), "low");
    }

    #[test]
    fn nomes_curtos_das_janelas() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert_eq!(nome_curto(Some(300), "x"), "5h");
            assert_eq!(
                nome_curto(Some(10080), "x"),
                t!("dash.nuvem.contas_janela_sem")
            );
            assert_eq!(nome_curto(Some(43200), "x"), "30d");
            assert_eq!(nome_curto(Some(45), "x"), "45min");
            assert_eq!(nome_curto(None, "Semana"), "Semana");
        });
    }

    #[test]
    fn redefinicao_e_a_janela_que_reinicia_primeiro() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            let agora = 1_000_000i64;
            let lim = |em: Option<i64>| LimiteUso {
                reinicia_em: em,
                ..Default::default()
            };
            let limites = [
                lim(Some(agora + 4 * 3600 + 40 * 60)),
                lim(Some(agora + 24 * 3600 + 21 * 3600)),
                lim(Some(agora - 5)),
                lim(None),
            ];
            assert_eq!(
                texto_redefinicao(&limites, agora),
                t!(
                    "dash.nuvem.contas_redefinicao_h_min",
                    horas = 4,
                    minutos = 40
                )
            );
            assert_eq!(
                texto_redefinicao(&[lim(Some(agora + 12 * 86_400 + 13 * 3600))], agora),
                t!(
                    "dash.nuvem.contas_redefinicao_d_h",
                    dias = 12,
                    dias_rotulo = t!("dash.nuvem.dia_varios"),
                    horas = 13
                )
            );
            assert_eq!(
                texto_redefinicao(&[lim(Some(agora + 86_400 + 3600))], agora),
                t!(
                    "dash.nuvem.contas_redefinicao_d_h",
                    dias = 1,
                    dias_rotulo = t!("dash.nuvem.dia_um"),
                    horas = 1
                )
            );
            assert_eq!(
                texto_redefinicao(&[lim(Some(agora + 30))], agora),
                t!("dash.nuvem.contas_redefinicao_min", minutos = 1)
            );
            assert_eq!(texto_redefinicao(&[lim(None)], agora), "");
        });
    }

    #[test]
    fn saida_vazia_vira_o_aviso_e_json_ruim_nao_quebra() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert_eq!(conta_de_saida("").erro, texto_sem_comando());
            assert_eq!(conta_de_saida("  \n").erro, texto_sem_comando());
            let ruim = conta_de_saida("isto não é json");
            assert_eq!(
                ruim.erro,
                rust_i18n::t!("dash.nuvem.contas_erro_leitura").to_string()
            );
            let log = conta_de_saida("stderr\n{\"conta\":\"a\"}");
            assert_eq!(log.conta, "a");
        });
    }

    #[test]
    fn so_as_contas_logadas_aparecem() {
        let dados = json!({"provedores": [
            {"id": "cli-codex", "nome": "Codex", "cli": {"logado": true}},
            {"id": "cli-claude", "nome": "Claude Code", "cli": {"logado": false}},
            {"id": "openai", "nome": "OpenAI"}
        ]});
        assert_eq!(
            ids_logados(&dados),
            vec![("cli-codex".to_string(), "Codex".to_string())]
        );
    }
}
