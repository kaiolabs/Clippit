//! O que está acontecendo com uma assinatura enquanto o Clippit instala o programa ou espera o login.
//!
//! Só dados e regras, sem widgets: a página guarda uma `Tarefa` por provedor, aplica nela cada linha JSON
//! que o `clippit-correct` imprime (`--provedor-instalar`, `--provedor-entrar`) e desenha o resultado.
//! Assim dá para testar o que a pessoa vê sem abrir janela.

use super::apresentacao::{subtitulo_conta, subtitulo_programa, texto};
use rust_i18n::t;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Servico {
    Instalar,
    Entrar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    /// O programa está trabalhando: o botão fica parado.
    Rodando,
    /// Deu certo; falta a lista ler o estado novo (o botão fica parado até lá, sem piscar o estado velho).
    Concluida,
    Falhou,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tarefa {
    pub servico: Servico,
    pub estado: Estado,
    /// O que a linha mostra: o passo de agora ou, se falhou, o motivo.
    pub texto: String,
    pub progresso: Option<u64>,
    /// A página de login que o programa abriu, para quem precisar abrir de novo.
    pub url: Option<String>,
}

impl Tarefa {
    pub fn comecar(servico: Servico) -> Self {
        let texto = match servico {
            Servico::Instalar => t!("dash.nuvem.tarefa_prep_instalar"),
            Servico::Entrar => t!("dash.nuvem.tarefa_prep_entrar"),
        };
        Self {
            servico,
            estado: Estado::Rodando,
            texto: texto.into(),
            progresso: None,
            url: None,
        }
    }

    /// Rodando ou esperando a lista se atualizar: nenhum botão pode começar outra tarefa agora.
    pub fn em_andamento(&self) -> bool {
        matches!(self.estado, Estado::Rodando | Estado::Concluida)
    }

    /// Aplica uma linha do `clippit-correct`. Depois que a tarefa acabou (certo ou errado) o resto é ignorado.
    pub fn receber(&mut self, ev: &Value) {
        if self.estado != Estado::Rodando {
            return;
        }
        let Some(passo) = ev["estado"].as_str() else {
            return;
        };
        match (self.servico, passo) {
            (_, "erro") => {
                self.estado = Estado::Falhou;
                self.progresso = None;
                self.texto =
                    texto(ev, "erro")
                        .map(String::from)
                        .unwrap_or_else(|| match self.servico {
                            Servico::Instalar => t!("dash.nuvem.tarefa_erro_instalar").into(),
                            Servico::Entrar => t!("dash.nuvem.tarefa_erro_entrar").into(),
                        });
            }
            (Servico::Instalar, "baixando") => self.texto = t!("dash.nuvem.tarefa_baixando").into(),
            (Servico::Instalar, "instalando") => {
                if let Some(pct) = ev["progresso"].as_u64() {
                    let pct = pct.min(100);
                    self.progresso = Some(pct);
                    self.texto = t!("dash.nuvem.tarefa_instalando_pct", pct = pct).into();
                } else if let Some(linha) = texto(ev, "linha") {
                    self.texto = t!("dash.nuvem.tarefa_instalando_linha", linha = linha).into();
                }
            }
            (Servico::Instalar, "ok") => {
                self.estado = Estado::Concluida;
                self.texto = if ev["ja_instalado"].as_bool() == Some(true) {
                    t!("dash.nuvem.tarefa_ja_instalado").into()
                } else {
                    t!("dash.nuvem.tarefa_instalado").into()
                };
            }
            (Servico::Entrar, "aguardando") => {
                self.texto = t!("dash.nuvem.tarefa_login_aguardando").into();
            }
            (Servico::Entrar, "navegador") => {
                self.url = texto(ev, "url")
                    .filter(|u| u.starts_with("https://"))
                    .map(String::from);
            }
            (Servico::Entrar, "ok") => {
                self.estado = Estado::Concluida;
                self.texto = t!("dash.nuvem.tarefa_conectado").into();
            }
            _ => {}
        }
    }

    pub fn interrompida(&mut self) {
        if self.estado != Estado::Rodando {
            return;
        }
        self.estado = Estado::Falhou;
        self.progresso = None;
        self.texto = match self.servico {
            Servico::Instalar => t!("dash.nuvem.tarefa_instalar_parou").into(),
            Servico::Entrar => t!("dash.nuvem.tarefa_login_parou").into(),
        };
    }

    fn falhou(&self, servico: Servico) -> bool {
        self.estado == Estado::Falhou && self.servico == servico
    }
}

/// O que o botão da assinatura faz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acao {
    Instalar,
    Entrar,
    Modelos,
    VerSite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Botao {
    pub rotulo: String,
    /// `None`: o botão aparece, mas parado (algo está em andamento).
    pub acao: Option<Acao>,
}

fn botao(rotulo: impl Into<String>, acao: Option<Acao>) -> Option<Botao> {
    Some(Botao {
        rotulo: rotulo.into(),
        acao,
    })
}

/// O passo seguinte da assinatura num botão só: instalar, entrar ou escolher os modelos.
pub fn botao_principal(cli: &Value, tarefa: Option<&Tarefa>) -> Option<Botao> {
    if let Some(t) = tarefa.filter(|t| t.em_andamento()) {
        return match (t.estado, t.servico, t.progresso) {
            (Estado::Concluida, ..) => botao(t!("dash.nuvem.tarefa_atualizando"), None),
            (_, Servico::Instalar, Some(pct)) => botao(format!("{pct}%"), None),
            (_, Servico::Instalar, None) => botao(t!("dash.nuvem.tarefa_instalando"), None),
            (_, Servico::Entrar, _) => botao(t!("dash.nuvem.tarefa_entrando"), None),
        };
    }
    let de_novo = |servico: Servico, rotulo: String| {
        if tarefa.is_some_and(|t| t.falhou(servico)) {
            t!("dash.nuvem.tarefa_tentar_de_novo").into()
        } else {
            rotulo
        }
    };
    if cli["instalado"].as_bool() != Some(true) {
        if cli["instalavel"].as_bool() == Some(true) {
            return botao(
                de_novo(Servico::Instalar, t!("dash.nuvem.tarefa_instalar").into()),
                Some(Acao::Instalar),
            );
        }
        return texto(cli, "docs_url")
            .and_then(|_| botao(t!("dash.nuvem.tarefa_como_instalar"), Some(Acao::VerSite)));
    }
    if cli["logado"].as_bool() != Some(true) {
        return botao(
            de_novo(Servico::Entrar, t!("dash.nuvem.tarefa_entrar").into()),
            Some(Acao::Entrar),
        );
    }
    botao(
        t!("dash.nuvem.tarefa_escolher_modelos"),
        Some(Acao::Modelos),
    )
}

/// Linha "Programa": o andamento da instalação, o motivo de ela ter falhado, ou onde o programa está.
pub fn texto_programa(cli: &Value, tarefa: Option<&Tarefa>) -> String {
    let instalado = cli["instalado"].as_bool() == Some(true);
    match tarefa {
        Some(t)
            if t.servico == Servico::Instalar
                && (t.em_andamento() || (t.estado == Estado::Falhou && !instalado)) =>
        {
            t.texto.clone()
        }
        _ => subtitulo_programa(cli),
    }
}

/// Linha "Conta": o andamento do login, o motivo de ele ter falhado, ou como a pessoa entrou.
pub fn texto_conta(cli: &Value, tarefa: Option<&Tarefa>) -> String {
    let pendente =
        cli["instalado"].as_bool() == Some(true) && cli["logado"].as_bool() != Some(true);
    match tarefa {
        Some(t)
            if t.servico == Servico::Entrar
                && (t.em_andamento() || (t.estado == Estado::Falhou && pendente)) =>
        {
            t.texto.clone()
        }
        _ => subtitulo_conta(cli),
    }
}

/// A página de login, enquanto o programa espera a pessoa terminar nela.
pub fn url_de_login(tarefa: Option<&Tarefa>) -> Option<&str> {
    tarefa
        .filter(|t| t.servico == Servico::Entrar && t.estado == Estado::Rodando)
        .and_then(|t| t.url.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::ia_ref::parse_json_resposta;
    use crate::ui::testes_i18n::com_idioma;
    use serde_json::json;

    macro_rules! pt {
        ($e:expr) => {
            com_idioma("pt", || $e)
        };
    }

    // Resposta real do backend (`clippit-correct --provedores`); o teste `test_comandos.py` confere
    // que o backend continua produzindo esta forma.
    const PROVEDORES: &str = include_str!("../../../tests/fixtures/provedores.json");

    fn cli_do_backend(id: &str) -> Value {
        parse_json_resposta(PROVEDORES)["provedores"]
            .as_array()
            .and_then(|todos| todos.iter().find(|p| p["id"] == id))
            .unwrap_or_else(|| panic!("o exemplo do backend não tem o provedor {id}"))["cli"]
            .clone()
    }

    fn evento(linha: &str) -> Value {
        parse_json_resposta(linha)
    }

    /// Aplica as linhas na ordem em que o `clippit-correct` as imprime.
    fn rodar(servico: Servico, linhas: &[&str]) -> Tarefa {
        let mut t = Tarefa::comecar(servico);
        for l in linhas {
            t.receber(&evento(l));
        }
        t
    }

    #[test]
    fn instalacao_do_comeco_ao_fim() {
        pt!({
            let mut t = Tarefa::comecar(Servico::Instalar);
            assert_eq!(t.texto, "Preparando a instalação…");
            t.receber(&evento(r#"{"estado": "baixando"}"#));
            assert_eq!(t.texto, "Baixando o instalador…");
            t.receber(&evento(r#"{"estado": "instalando", "progresso": 42}"#));
            assert_eq!(
                (t.progresso, t.texto.as_str()),
                (Some(42), "Instalando… 42%")
            );
            t.receber(&evento(
                r#"{"estado": "instalando", "linha": "Downloading Codex"}"#,
            ));
            // A linha de texto troca o que está escrito, mas o botão continua com a última porcentagem.
            assert_eq!(t.texto, "Instalando… Downloading Codex");
            assert_eq!(t.progresso, Some(42));
            assert_eq!(t.estado, Estado::Rodando);
            t.receber(&evento(
            r#"{"estado": "ok", "caminho": "/h/.local/bin/codex", "origem": "~/.local/bin", "versao": "0.171.0"}"#,
        ));
            assert_eq!(
                (t.estado, t.texto.as_str()),
                (Estado::Concluida, "Instalado")
            );
        });
    }

    #[test]
    fn programa_que_ja_existia() {
        pt!({
            let t = rodar(
                Servico::Instalar,
                &[r#"{"estado": "ok", "caminho": "/x/claude", "ja_instalado": true}"#],
            );
            assert_eq!(
                (t.estado, t.texto.as_str()),
                (Estado::Concluida, "Já estava instalado")
            );
        });
    }

    #[test]
    fn porcentagem_nunca_passa_de_cem() {
        let t = rodar(
            Servico::Instalar,
            &[r#"{"estado": "instalando", "progresso": 250}"#],
        );
        assert_eq!(t.progresso, Some(100));
    }

    #[test]
    fn erro_da_instalacao_mostra_o_motivo() {
        pt!({
            let t = rodar(
                Servico::Instalar,
                &[
                    r#"{"estado": "baixando"}"#,
                    r#"{"estado": "erro", "erro": "Sem conexão com o site do instalador."}"#,
                ],
            );
            assert_eq!(t.estado, Estado::Falhou);
            assert_eq!(t.texto, "Sem conexão com o site do instalador.");
            // Sem motivo, ainda diz que falhou.
            let sem_motivo = rodar(Servico::Instalar, &[r#"{"estado": "erro"}"#]);
            assert_eq!(sem_motivo.texto, "A instalação falhou");
            let sem_motivo = rodar(Servico::Entrar, &[r#"{"estado": "erro"}"#]);
            assert_eq!(sem_motivo.texto, "Não consegui entrar");
        });
    }

    #[test]
    fn login_do_comeco_ao_fim() {
        pt!({
            let mut t = Tarefa::comecar(Servico::Entrar);
            assert_eq!(t.texto, "Abrindo o login…");
            t.receber(&evento(r#"{"estado": "aguardando"}"#));
            assert_eq!(
                t.texto,
                "Abrimos a página de login. Termine lá e volte aqui."
            );
            t.receber(&evento(
                r#"{"estado": "navegador", "url": "https://claude.ai/oauth/authorize?code=true"}"#,
            ));
            // A página aparece num botão, não no texto.
            assert_eq!(
                t.url.as_deref(),
                Some("https://claude.ai/oauth/authorize?code=true")
            );
            assert_eq!(
                t.texto,
                "Abrimos a página de login. Termine lá e volte aqui."
            );
            t.receber(&evento(r#"{"estado": "ok", "conta": "claude.ai"}"#));
            assert_eq!(
                (t.estado, t.texto.as_str()),
                (Estado::Concluida, "Conectado")
            );
        });
    }

    #[test]
    fn so_abre_pagina_https() {
        for url in [
            "http://x.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "",
        ] {
            let linha = json!({"estado": "navegador", "url": url}).to_string();
            let t = rodar(Servico::Entrar, &[linha.as_str()]);
            assert_eq!(t.url, None, "{url}");
        }
    }

    #[test]
    fn eventos_de_outro_servico_ou_desconhecidos_sao_ignorados() {
        pt!({
            // Um "baixando" no login (ou o contrário) não mexe em nada.
            let t = rodar(Servico::Entrar, &[r#"{"estado": "baixando"}"#]);
            assert_eq!(t, Tarefa::comecar(Servico::Entrar));
            let t = rodar(
                Servico::Instalar,
                &[
                    r#"{"estado": "aguardando"}"#,
                    r#"{"estado": "futuro"}"#,
                    "isto não é json",
                    "null",
                ],
            );
            assert_eq!(t, Tarefa::comecar(Servico::Instalar));
            // "instalando" sem progresso nem linha também não muda o texto.
            let t = rodar(Servico::Instalar, &[r#"{"estado": "instalando"}"#]);
            assert_eq!(t, Tarefa::comecar(Servico::Instalar));
        });
    }

    #[test]
    fn depois_de_acabar_o_resto_e_ignorado() {
        let t = rodar(
            Servico::Instalar,
            &[
                r#"{"estado": "erro", "erro": "falhou"}"#,
                r#"{"estado": "instalando", "progresso": 90}"#,
                r#"{"estado": "ok"}"#,
            ],
        );
        assert_eq!(
            (t.estado, t.texto.as_str(), t.progresso),
            (Estado::Falhou, "falhou", None)
        );
        let mut t = rodar(Servico::Instalar, &[r#"{"estado": "ok"}"#]);
        t.interrompida();
        assert_eq!(t.estado, Estado::Concluida);
    }

    #[test]
    fn programa_que_parou_sem_avisar() {
        pt!({
            let mut t = rodar(Servico::Instalar, &[r#"{"estado": "baixando"}"#]);
            t.interrompida();
            assert_eq!(t.estado, Estado::Falhou);
            assert_eq!(
                t.texto,
                "A instalação parou antes de terminar. Tente de novo."
            );
            let mut t = Tarefa::comecar(Servico::Entrar);
            t.interrompida();
            assert_eq!(t.texto, "O login parou antes de terminar. Tente de novo.");
        });
    }

    #[test]
    fn botao_segue_o_estado_do_programa() {
        pt!({
            let b = |cli: &Value, t: Option<&Tarefa>| botao_principal(cli, t);
            let sem_programa = cli_do_backend("cli-codex");
            assert_eq!(
                b(&sem_programa, None),
                Some(Botao {
                    rotulo: "Instalar".into(),
                    acao: Some(Acao::Instalar)
                })
            );
            let sem_conta = json!({"instalado": true, "logado": false});
            assert_eq!(
                b(&sem_conta, None),
                Some(Botao {
                    rotulo: "Entrar".into(),
                    acao: Some(Acao::Entrar)
                })
            );
            let pronto = cli_do_backend("cli-claude");
            assert_eq!(
                b(&pronto, None),
                Some(Botao {
                    rotulo: "Escolher modelos…".into(),
                    acao: Some(Acao::Modelos)
                })
            );
        });
    }

    #[test]
    fn sem_instalador_oferece_o_site() {
        pt!({
            let com_site =
                json!({"instalado": false, "instalavel": false, "docs_url": "https://x.com/"});
            assert_eq!(
                botao_principal(&com_site, None),
                Some(Botao {
                    rotulo: "Como instalar".into(),
                    acao: Some(Acao::VerSite)
                })
            );
            // Programa do usuário, sem receita nem site: nenhum botão (a linha já diz o que falta).
            let nada = json!({"instalado": false, "instalavel": false, "docs_url": ""});
            assert_eq!(botao_principal(&nada, None), None);
        });
    }

    #[test]
    fn botao_parado_enquanto_trabalha() {
        pt!({
            let cli = cli_do_backend("cli-codex");
            let mut t = Tarefa::comecar(Servico::Instalar);
            assert_eq!(
                botao_principal(&cli, Some(&t)),
                Some(Botao {
                    rotulo: "Instalando…".into(),
                    acao: None
                })
            );
            t.receber(&evento(r#"{"estado": "instalando", "progresso": 7}"#));
            assert_eq!(
                botao_principal(&cli, Some(&t)),
                Some(Botao {
                    rotulo: "7%".into(),
                    acao: None
                })
            );
            t.receber(&evento(r#"{"estado": "ok"}"#));
            assert_eq!(
                botao_principal(&cli, Some(&t)),
                Some(Botao {
                    rotulo: "Atualizando…".into(),
                    acao: None
                })
            );
            let login = Tarefa::comecar(Servico::Entrar);
            assert_eq!(
                botao_principal(&json!({"instalado": true}), Some(&login)),
                Some(Botao {
                    rotulo: "Entrando…".into(),
                    acao: None
                })
            );
        });
    }

    #[test]
    fn depois_de_falhar_o_botao_tenta_de_novo() {
        pt!({
            let falha = rodar(Servico::Instalar, &[r#"{"estado": "erro", "erro": "x"}"#]);
            assert_eq!(
                botao_principal(&cli_do_backend("cli-codex"), Some(&falha)),
                Some(Botao {
                    rotulo: "Tentar de novo".into(),
                    acao: Some(Acao::Instalar)
                })
            );
            let falha = rodar(Servico::Entrar, &[r#"{"estado": "erro", "erro": "x"}"#]);
            let sem_conta = json!({"instalado": true, "logado": false});
            assert_eq!(
                botao_principal(&sem_conta, Some(&falha)),
                Some(Botao {
                    rotulo: "Tentar de novo".into(),
                    acao: Some(Acao::Entrar)
                })
            );
            // A falha do login não muda o rótulo de instalar (e vice-versa).
            assert_eq!(
                botao_principal(&cli_do_backend("cli-codex"), Some(&falha)).map(|b| b.rotulo),
                Some("Instalar".to_string())
            );
        });
    }

    #[test]
    fn linha_do_programa_mostra_o_andamento_ou_o_estado() {
        pt!({
            let codex = cli_do_backend("cli-codex");
            assert_eq!(
                texto_programa(&codex, None),
                "Não achei o programa neste computador"
            );
            let mut t = Tarefa::comecar(Servico::Instalar);
            t.receber(&evento(r#"{"estado": "instalando", "progresso": 42}"#));
            assert_eq!(texto_programa(&codex, Some(&t)), "Instalando… 42%");
            t.receber(&evento(r#"{"estado": "erro", "erro": "Sem rede."}"#));
            assert_eq!(texto_programa(&codex, Some(&t)), "Sem rede.");
            // O motivo velho some quando o programa passou a existir (instalado por fora, por exemplo).
            let claude = cli_do_backend("cli-claude");
            assert_eq!(
                texto_programa(&claude, Some(&t)),
                "Instalado · versão 2.1.330 · ~/.local/bin"
            );
            // Uma tarefa de login não fala pela linha do programa.
            let login = Tarefa::comecar(Servico::Entrar);
            assert_eq!(
                texto_programa(&codex, Some(&login)),
                "Não achei o programa neste computador"
            );
        });
    }

    #[test]
    fn linha_da_conta_mostra_o_andamento_ou_o_estado() {
        pt!({
            let sem_conta = json!({"instalado": true, "logado": false});
            assert_eq!(
                texto_conta(&sem_conta, None),
                "Você ainda não entrou na conta"
            );
            let mut t = Tarefa::comecar(Servico::Entrar);
            t.receber(&evento(r#"{"estado": "aguardando"}"#));
            assert_eq!(
                texto_conta(&sem_conta, Some(&t)),
                "Abrimos a página de login. Termine lá e volte aqui."
            );
            t.receber(&evento(
                r#"{"estado": "erro", "erro": "O login não foi concluído."}"#,
            ));
            assert_eq!(
                texto_conta(&sem_conta, Some(&t)),
                "O login não foi concluído."
            );
            // Já conectado (por outro caminho): vale o estado do backend, não o erro velho.
            let pronto = cli_do_backend("cli-claude");
            assert_eq!(texto_conta(&pronto, Some(&t)), "Conectado com claude.ai");
        });
    }

    #[test]
    fn pagina_de_login_so_enquanto_espera() {
        assert_eq!(url_de_login(None), None);
        let mut t = Tarefa::comecar(Servico::Entrar);
        assert_eq!(url_de_login(Some(&t)), None);
        t.receber(&evento(
            r#"{"estado": "navegador", "url": "https://x.com/login"}"#,
        ));
        assert_eq!(url_de_login(Some(&t)), Some("https://x.com/login"));
        t.receber(&evento(r#"{"estado": "ok"}"#));
        assert_eq!(url_de_login(Some(&t)), None);
    }
}
