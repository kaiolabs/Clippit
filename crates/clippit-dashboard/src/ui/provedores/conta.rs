//! Card "Contas e uso" (`--provedor-conta`).
//!
//! A leitura da conta sobe o programa do provedor (alguns segundos): roda em segundo plano, nunca na
//! thread da janela, e cada conta aparece como "Lendo a conta…" até a resposta chegar.

use super::grupo::GrupoDinamico;
use crate::ui::backend::run_async;
use crate::ui::ia_ref::parse_json_resposta;
use crate::ui::provedores::widgets::botao;
use crate::ui::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::RefCell;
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
    let dias = falta / 86_400;
    let horas = falta / 3600;
    let minutos = (falta % 3600) / 60;
    if dias > 0 {
        // A janela da semana: "143 h 20 min" ninguém lê, "5 d 23 h" sim.
        format!("reinicia em {dias} d {} h", (falta % 86_400) / 3600)
    } else if horas > 0 {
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

/// "k***@gmail.com · Plano Plus — Dado do último uso · há 3 min": o que aparece sob o nome da conta.
pub fn subtitulo_conta(conta: &ContaResposta, agora: i64) -> String {
    let mut sub = conta.conta.clone();
    if !conta.plano.is_empty() {
        if !sub.is_empty() {
            sub.push_str(" · ");
        }
        sub.push_str(&format!("Plano {}", conta.plano));
    }
    let extra = texto_atualizado(&conta.origem, conta.atualizado, agora);
    if !extra.is_empty() {
        if !sub.is_empty() {
            sub.push_str(" — ");
        }
        sub.push_str(&extra);
    }
    if sub.is_empty() {
        "Conta conectada".to_string()
    } else {
        sub
    }
}

/// A saída de `--provedor-conta` como resposta; vazia (programa que não existe, que travou) vira o aviso.
pub fn conta_de_saida(saida: &str) -> ContaResposta {
    if saida.trim().is_empty() {
        return ContaResposta {
            erro: texto_sem_comando().into(),
            ..Default::default()
        };
    }
    parse_conta(&parse_json_resposta(saida))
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

/// As linhas de uma conta, que são refeitas a cada leitura. O `AdwExpanderRow`, como o grupo (ver
/// `GrupoDinamico`), só tira o que recebeu em `add_row`: um laço "tira o último filho" nunca termina.
#[derive(Clone)]
struct LinhasDaConta {
    exp: adw::ExpanderRow,
    linhas: Rc<RefCell<Vec<gtk::Widget>>>,
}

impl LinhasDaConta {
    fn nova(exp: &adw::ExpanderRow) -> Self {
        Self {
            exp: exp.clone(),
            linhas: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn adicionar(&self, linha: &impl IsA<gtk::Widget>) {
        self.exp.add_row(linha);
        self.linhas.borrow_mut().push(linha.clone().upcast());
    }

    fn limpar(&self) {
        for linha in self.linhas.borrow_mut().drain(..) {
            self.exp.remove(&linha);
        }
    }
}

fn adicionar_linhas(ui: &LinhasDaConta, conta: &ContaResposta, agora: i64) {
    if !conta.erro.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title(&conta.erro);
        row.add_css_class("warning");
        ui.adicionar(&row);
        return;
    }
    if conta.limites.is_empty() && conta.conta.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title(texto_sem_comando());
        ui.adicionar(&row);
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
        ui.adicionar(&row);
    }
}

/// Mostra o que `--provedor-conta` respondeu, com o botão de ler de novo no fim.
fn mostrar_conta(ui: &LinhasDaConta, id: &str, nome: &str, conta: &ContaResposta) {
    ui.limpar();
    let agora = agora_epoch();
    ui.exp.set_title(nome);
    ui.exp.set_subtitle(&subtitulo_conta(conta, agora));
    adicionar_linhas(ui, conta, agora);
    let btn = botao("Atualizar");
    btn.set_icon_name("view-refresh-symbolic");
    let row_btn = adw::ActionRow::new();
    row_btn.add_suffix(&btn);
    ui.adicionar(&row_btn);
    btn.connect_clicked({
        let ui = ui.clone();
        let (id, nome) = (id.to_string(), nome.to_string());
        move |_| carregar_conta(&ui, &id, &nome)
    });
}

/// Lê a conta em segundo plano: a janela segue respondendo enquanto o programa do provedor sobe.
fn carregar_conta(ui: &LinhasDaConta, id: &str, nome: &str) {
    ui.limpar();
    ui.exp.set_title(nome);
    ui.exp.set_subtitle("Lendo a conta…");
    let ui = ui.clone();
    let (id_s, nome_s) = (id.to_string(), nome.to_string());
    run_async(&["--provedor-conta", id], move |saida| {
        mostrar_conta(&ui, &id_s, &nome_s, &conta_de_saida(&saida));
    });
}

#[allow(clippy::type_complexity)]
pub fn construir(atualizar_provedores: Rc<dyn Fn(Rc<dyn Fn(Value)>)>) -> adw::PreferencesGroup {
    let grupo = adw::PreferencesGroup::new();
    grupo.set_title("Contas e uso");
    let linhas = GrupoDinamico::novo(&grupo);

    let repintar = {
        let linhas = linhas.clone();
        Rc::new(move || {
            linhas.limpar();
            let carregando = adw::ActionRow::new();
            carregando.set_title("Carregando…");
            linhas.adicionar(&carregando);
            atualizar_provedores(Rc::new({
                let linhas = linhas.clone();
                move |dados| {
                    linhas.limpar();
                    let contas = ids_logados(&dados);
                    if contas.is_empty() {
                        let row = adw::ActionRow::new();
                        row.set_title("Nenhuma conta de assinatura conectada.");
                        linhas.adicionar(&row);
                        return;
                    }
                    for (id, nome) in contas {
                        let exp = adw::ExpanderRow::new();
                        exp.add_action(&style::seta_expansor(&exp));
                        linhas.adicionar(&exp);
                        carregar_conta(&LinhasDaConta::nova(&exp), &id, &nome);
                    }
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
        let agora = 1_000_000i64;
        assert_eq!(texto_reinicia_em(Some(agora - 10), agora), "reiniciou");
        assert_eq!(
            texto_reinicia_em(Some(agora + 130 * 60), agora),
            "reinicia em 2 h 10 min"
        );
        assert_eq!(
            texto_reinicia_em(Some(agora + 45 * 60), agora),
            "reinicia em 45 min"
        );
        assert_eq!(
            texto_reinicia_em(Some(agora + (5 * 24 + 23) * 3600 + 13 * 60), agora),
            "reinicia em 5 d 23 h"
        );
        assert_eq!(
            texto_reinicia_em(Some(agora + 24 * 3600), agora),
            "reinicia em 1 d 0 h"
        );
        assert_eq!(texto_reinicia_em(None, agora), "reinício desconhecido");
    }

    #[test]
    fn cor_barra_acima_de_80() {
        assert_eq!(classe_barra(Some(81.0)), "high");
        assert_eq!(classe_barra(Some(10.0)), "normal");
        assert_eq!(classe_barra(None), "low");
    }

    #[test]
    fn subtitulo_junta_conta_plano_e_origem() {
        let agora = 1_000_000;
        let c = ContaResposta {
            conta: "k***@gmail.com".into(),
            plano: "Plus".into(),
            atualizado: agora - 180,
            origem: "último pedido".into(),
            ..Default::default()
        };
        assert_eq!(
            subtitulo_conta(&c, agora),
            "k***@gmail.com · Plano Plus — Dado do último uso · há 3 min"
        );
        let ao_vivo = ContaResposta {
            plano: "Pro".into(),
            origem: "ao vivo".into(),
            ..Default::default()
        };
        assert_eq!(subtitulo_conta(&ao_vivo, agora), "Plano Pro");
        assert_eq!(
            subtitulo_conta(&ContaResposta::default(), agora),
            "Conta conectada"
        );
    }

    #[test]
    fn saida_vazia_vira_o_aviso_e_json_ruim_nao_quebra() {
        assert_eq!(conta_de_saida("").erro, texto_sem_comando());
        assert_eq!(conta_de_saida("  \n").erro, texto_sem_comando());
        let ruim = conta_de_saida("isto não é json");
        assert!(ruim.limites.is_empty() && ruim.conta.is_empty());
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
