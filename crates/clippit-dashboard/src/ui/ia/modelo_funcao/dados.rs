//! O que a linha de uma função da IA mostra e oferece sobre o modelo dela.
//!
//! Só dados e regras, sem widgets: dá para testar o que a pessoa lê (o nome no botão, as opções do menu, os
//! avisos) sem abrir janela. Quem desenha é o `popover` e o `mod.rs` desta pasta.

use crate::ui::esforco;
use crate::ui::ia_ref::{
    corretor_rejeita_referencia, is_referencia_nuvem, modelo_local, nome_do_arquivo,
    nome_programa_corretor, nome_provedor_curto, nome_tarefa, parse_referencia_nuvem,
    rotulo_curto_nuvem,
};
use crate::ui::provedores::seletor::agente::{rotulo_acesso_id, rotulo_modo_curto};
use rust_i18n::t;
use serde_json::Value;
use std::collections::HashMap;

/// Uma função da IA: pode ser ligada e desligada e tem o próprio modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Funcao {
    /// O id da tarefa (`chat`, `acoes`…), o mesmo de `ia_ref::TAREFAS` e do `clippit-correct`.
    pub id: &'static str,
    /// A chave do `corretor.conf` com o modelo (`modelo_chat`): vazia = o padrão do computador.
    pub chave_modelo: &'static str,
    /// A chave do `corretor.conf` que liga e desliga a função (`ia_chat`).
    pub chave_liga: &'static str,
}

/// As funções, na ordem em que a página as mostra.
pub const FUNCOES: [Funcao; 5] = [
    Funcao {
        id: "chat",
        chave_modelo: "modelo_chat",
        chave_liga: "ia_chat",
    },
    Funcao {
        id: "acoes",
        chave_modelo: "modelo_acoes",
        chave_liga: "ia_acoes",
    },
    Funcao {
        id: "assistente",
        chave_modelo: "modelo_assistente",
        chave_liga: "ia_assistente",
    },
    Funcao {
        id: "corretor",
        chave_modelo: "modelo_corretor",
        chave_liga: "ia_corretor",
    },
    Funcao {
        id: "doutor",
        chave_modelo: "modelo_doutor",
        chave_liga: "ia_doutor",
    },
];

impl Funcao {
    pub fn titulo(&self) -> String {
        match self.id {
            "chat" => t!("dash.ia.chat_titulo").into(),
            "acoes" => t!("dash.ia.acoes_titulo").into(),
            "assistente" => t!("dash.ia.assistente_titulo").into(),
            "corretor" => t!("dash.ia.corretor_titulo").into(),
            "doutor" => t!("dash.ia.doutor_titulo").into(),
            outro => outro.to_string(),
        }
    }

    pub fn descricao(&self) -> String {
        match self.id {
            "chat" => t!("dash.ia.chat_desc").into(),
            "acoes" => t!("dash.ia.acoes_desc").into(),
            "assistente" => t!("dash.ia.assistente_desc").into(),
            "corretor" => t!("dash.ia.corretor_desc").into(),
            "doutor" => t!("dash.ia.doutor_desc").into(),
            _ => String::new(),
        }
    }

    /// A chave do `corretor.conf` com o nível de esforço da função (`esforco_chat`).
    pub fn chave_esforco(&self) -> String {
        esforco::chave(self.id)
    }
}

/// O que o botão do modelo escreve: duas linhas curtas e o nome inteiro para a dica.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rotulo {
    /// Linha de cima: o modelo ("Padrão", "claude-haiku-4-5", "Qwen3.5-4B-Q4_K_M").
    pub modelo: String,
    /// Linha de baixo: de onde ele vem ("No computador", "Claude Code · esforço Médio").
    pub origem: String,
    /// O nome inteiro, para a dica e para o leitor de tela.
    pub completo: String,
}

/// `valor` é o que está no `corretor.conf`: vazio (o padrão do computador), um caminho `.gguf` ou `provedor:modelo`.
/// `nivel` é o esforço guardado da função e só conta para a nuvem.
pub fn rotulo(valor: &str, nivel: Option<&str>) -> Rotulo {
    let valor = valor.trim();
    if valor.is_empty() {
        return Rotulo {
            modelo: t!("dash.ia.modelo_padrao").into(),
            origem: t!("dash.ia.modelo_no_computador").into(),
            completo: t!("dash.ia.modelo_padrao_completo").into(),
        };
    }
    if let Some((provedor, modelo)) = parse_referencia_nuvem(valor) {
        let programa = nome_provedor_curto(&provedor.to_lowercase());
        let origem = match nivel.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => t!(
                "dash.modelos.rotulo_nuvem_esforco",
                base = programa,
                nivel = esforco::rotulo(n)
            )
            .into(),
            None => programa,
        };
        return Rotulo {
            modelo: nome_curto_do_modelo(modelo),
            origem,
            completo: rotulo_curto_nuvem(valor, nivel),
        };
    }
    Rotulo {
        modelo: nome_do_arquivo(valor),
        origem: t!("dash.ia.modelo_no_computador").into(),
        completo: valor.to_string(),
    }
}

/// O id do modelo sem a data de lançamento no fim: "claude-haiku-4-5-20251001" vira "claude-haiku-4-5".
/// "padrao" é o modelo que o próprio programa escolhe.
pub fn nome_curto_do_modelo(modelo: &str) -> String {
    if modelo == "padrao" {
        return t!("dash.ia.modelo_padrao_do_programa").into();
    }
    match modelo.rsplit_once('-') {
        Some((resto, data))
            if !resto.is_empty() && data.len() == 8 && data.chars().all(|c| c.is_ascii_digit()) =>
        {
            resto.to_string()
        }
        _ => modelo.to_string(),
    }
}

/// O nome da função como a página a mostra ("Corretor com IA"), e não o da tarefa ("Corretor").
fn nome_da_funcao(id: &str) -> String {
    FUNCOES
        .iter()
        .find(|f| f.id == id)
        .map(Funcao::titulo)
        .unwrap_or_else(|| nome_tarefa(id))
}

/// Uma linha do menu do modelo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opcao {
    /// O que vai para o `corretor.conf`: vazio (o padrão), o caminho do arquivo ou `provedor:modelo`.
    pub valor: String,
    pub titulo: String,
    /// Texto curto à direita do título, na mesma linha (o tamanho do modelo, de onde ele vem).
    pub lateral: Option<String>,
    /// Frase embaixo do título, para o que precisa de explicação.
    pub detalhe: Option<String>,
    /// É o modelo que a função usa agora.
    pub marcada: bool,
    /// Ao escolher, levar também o esforço desta outra função (as opções "O mesmo de outra função").
    pub esforco_de: Option<&'static str>,
}

/// Um bloco do menu, com um título pequeno (ou sem título, o do padrão).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secao {
    pub titulo: Option<String>,
    pub opcoes: Vec<Opcao>,
    /// O que dizer quando a seção não tem nenhuma opção (só para "No computador", depois de procurar).
    pub vazio: Option<String>,
}

/// O que outra função usa hoje, para oferecer "o mesmo modelo".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outra {
    pub id: &'static str,
    pub valor: String,
    pub nivel: Option<String>,
}

pub struct Menu<'a> {
    pub funcao: &'a Funcao,
    /// O valor gravado agora.
    pub atual: &'a str,
    /// A pasta pessoal, para reconhecer `~/modelo.gguf` e `/home/ana/modelo.gguf` como o mesmo arquivo.
    pub casa: &'a str,
    /// A resposta do `clippit-correct --modelos`; `None` enquanto ainda não chegou.
    pub dados: Option<&'a Value>,
    pub rapido: &'a HashMap<String, bool>,
    pub outras: &'a [Outra],
    /// O computador roda os modelos no processador (sem placa de vídeo, ou o `device` pede `cpu`): o "padrão" é o
    /// modelo do processador, não o da placa.
    pub usa_cpu: bool,
}

fn expandir_casa(valor: &str, casa: &str) -> String {
    match valor.strip_prefix('~') {
        Some(resto) => format!("{casa}{resto}"),
        None => valor.to_string(),
    }
}

/// O mesmo arquivo, escrito com ou sem o `~`.
fn mesmo_valor(a: &str, b: &str, casa: &str) -> bool {
    a == b || expandir_casa(a, casa) == expandir_casa(b, casa)
}

/// O que o menu oferece: o padrão, os modelos do computador (com o arquivo escolhido à mão, se não está na lista),
/// o modelo de nuvem em uso e "o mesmo de outra função".
pub fn secoes(menu: &Menu) -> Vec<Secao> {
    let atual = menu.atual.trim();
    let marcada = |valor: &str| mesmo_valor(valor, atual, menu.casa);
    let catalogo: Vec<Value> = menu
        .dados
        .and_then(|d| d["catalogo"].as_array().cloned())
        .unwrap_or_default();

    // O modelo que o computador usa quando a função não escolhe nenhum: o da placa ou o do processador.
    let nome_padrao = menu.dados.and_then(|d| {
        let escolhido = |chave: &str| d["escolhidos"][chave].as_str().filter(|m| !m.is_empty());
        let (primeiro, segundo) = if menu.usa_cpu {
            ("cpu", "gpu")
        } else {
            ("gpu", "cpu")
        };
        escolhido(primeiro)
            .or_else(|| escolhido(segundo))
            .map(nome_do_arquivo)
    });
    let padrao = Opcao {
        valor: String::new(),
        titulo: t!("dash.ia.modelo_padrao").into(),
        lateral: None,
        detalhe: Some(match nome_padrao {
            Some(nome) => t!("dash.ia.modelo_padrao_detalhe_nome", nome = nome).into(),
            None => t!("dash.ia.modelo_padrao_detalhe").into(),
        }),
        marcada: atual.is_empty(),
        esforco_de: None,
    };
    let mut saida = vec![Secao {
        titulo: None,
        opcoes: vec![padrao],
        vazio: None,
    }];

    // No computador: cada modelo de texto achado e, se for o caso, o arquivo escolhido que não está entre eles.
    let mut locais: Vec<Opcao> = Vec::new();
    if let Some(dados) = menu.dados {
        for m in dados["locais"].as_array().into_iter().flatten() {
            if m["tipo"].as_str() != Some("texto") {
                continue;
            }
            let caminho = m["caminho"].as_str().unwrap_or("");
            let (nome, tam) = modelo_local(m, &catalogo);
            locais.push(Opcao {
                valor: caminho.to_string(),
                titulo: nome,
                lateral: Some(tam),
                detalhe: None,
                marcada: marcada(caminho),
                esforco_de: None,
            });
        }
    }
    let arquivo_de_fora =
        !atual.is_empty() && !is_referencia_nuvem(atual) && !locais.iter().any(|o| o.marcada);
    if arquivo_de_fora {
        locais.insert(
            0,
            Opcao {
                valor: atual.to_string(),
                titulo: nome_do_arquivo(atual),
                lateral: Some(t!("dash.ia.modelo_arquivo").into()),
                detalhe: None,
                marcada: true,
                esforco_de: None,
            },
        );
    }
    saida.push(Secao {
        titulo: Some(t!("dash.ia.modelo_secao_computador").into()),
        vazio: (locais.is_empty() && menu.dados.is_some())
            .then(|| t!("dash.ia.modelo_sem_locais").into()),
        opcoes: locais,
    });

    // Na nuvem: o modelo em uso. Trocar por outro é na janela "Escolher modelo da nuvem…".
    if is_referencia_nuvem(atual) {
        let r = rotulo(atual, None);
        saida.push(Secao {
            titulo: Some(t!("dash.ia.modelo_secao_nuvem").into()),
            opcoes: vec![Opcao {
                valor: atual.to_string(),
                titulo: r.modelo,
                lateral: Some(r.origem),
                detalhe: None,
                marcada: true,
                esforco_de: None,
            }],
            vazio: None,
        });
    }

    // O mesmo de outra função: só modelos de nuvem que a pessoa já escolheu (o Corretor não aceita os lentos).
    let outras: Vec<Opcao> = menu
        .outras
        .iter()
        .filter(|o| o.id != menu.funcao.id)
        .filter(|o| is_referencia_nuvem(&o.valor) && !mesmo_valor(&o.valor, atual, menu.casa))
        .filter(|o| {
            menu.funcao.id != "corretor" || !corretor_rejeita_referencia(&o.valor, menu.rapido)
        })
        .map(|o| Opcao {
            valor: o.valor.clone(),
            titulo: t!("dash.ia.modelo_igual_a", nome = nome_da_funcao(o.id)).into(),
            lateral: None,
            detalhe: Some(rotulo(&o.valor, o.nivel.as_deref()).completo),
            marcada: false,
            esforco_de: Some(o.id),
        })
        .collect();
    if !outras.is_empty() {
        saida.push(Secao {
            titulo: Some(t!("dash.ia.modelo_secao_outras").into()),
            opcoes: outras,
            vazio: None,
        });
    }
    saida
}

/// Algo que a pessoa precisa saber sobre o modelo da função, mostrado numa faixa embaixo da linha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aviso {
    /// O modelo é de nuvem e a nuvem está desligada: a função não consegue usá-lo.
    NuvemDesligada { modelo: String },
    /// O Corretor tem de responder em menos de um segundo e o programa escolhido leva vários.
    CorretorLento { programa: String, quem: String },
}

/// O que a faixa de aviso faz ao clicar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcaoDoAviso {
    /// Abre a tela Nuvem e assinaturas.
    LigarNuvem,
    /// Abre o menu de modelos da própria função.
    TrocarModelo,
}

impl Aviso {
    pub fn titulo(&self) -> String {
        match self {
            Aviso::NuvemDesligada { .. } => t!("dash.ia.aviso_nuvem_titulo").into(),
            Aviso::CorretorLento { .. } => t!("dash.ia.aviso_corretor_titulo").into(),
        }
    }

    pub fn descricao(&self) -> String {
        match self {
            Aviso::NuvemDesligada { modelo } => {
                t!("dash.ia.aviso_nuvem_desc", modelo = modelo).into()
            }
            Aviso::CorretorLento { programa, quem } => t!(
                "dash.ia.aviso_corretor_desc",
                programa = programa,
                quem = quem
            )
            .into(),
        }
    }

    pub fn rotulo_da_acao(&self) -> String {
        match self {
            Aviso::NuvemDesligada { .. } => t!("dash.ia.aviso_nuvem_ligar").into(),
            Aviso::CorretorLento { .. } => t!("dash.ia.aviso_corretor_trocar").into(),
        }
    }

    pub fn acao(&self) -> AcaoDoAviso {
        match self {
            Aviso::NuvemDesligada { .. } => AcaoDoAviso::LigarNuvem,
            Aviso::CorretorLento { .. } => AcaoDoAviso::TrocarModelo,
        }
    }
}

/// O aviso da função, se tem um. A nuvem desligada vale para qualquer função (com ela desligada o backend recusa
/// o pedido); o Corretor lento só para o Corretor. `rapido` diz, por provedor, se ele responde em menos de 1 s.
pub fn aviso(
    funcao: &Funcao,
    valor: &str,
    nuvem_ligada: bool,
    rapido: &HashMap<String, bool>,
    reserva_local: bool,
) -> Option<Aviso> {
    let valor = valor.trim();
    parse_referencia_nuvem(valor)?;
    if !nuvem_ligada {
        return Some(Aviso::NuvemDesligada {
            modelo: rotulo_curto_nuvem(valor, None),
        });
    }
    if funcao.id == "corretor" && corretor_rejeita_referencia(valor, rapido) {
        let quem = if reserva_local {
            t!("dash.modelos.quem_corrige_local")
        } else {
            t!("dash.modelos.quem_corrige_dicionario")
        };
        return Some(Aviso::CorretorLento {
            programa: nome_programa_corretor(valor),
            quem: quem.into(),
        });
    }
    None
}

/// O que uma função tem gravado no `corretor.conf`, para saber quais usam um provedor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Escolha {
    pub funcao: Funcao,
    pub ligada: bool,
    pub valor: String,
    pub nivel: Option<String>,
}

/// Uma função que está com o modelo de um provedor (assinatura, chave de API ou servidor), e não o do computador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsoDeProvedor {
    pub funcao: Funcao,
    /// O id do provedor (`cli-claude`, `openrouter`…).
    pub provedor: String,
    pub modelo: Rotulo,
}

/// As funções ligadas que usam um provedor, na ordem em que a página as mostra. Função desligada não usa nada.
pub fn usos_de_provedor(escolhas: &[Escolha]) -> Vec<UsoDeProvedor> {
    escolhas
        .iter()
        .filter(|e| e.ligada)
        .filter_map(|e| {
            let valor = e.valor.trim();
            let (provedor, _) = parse_referencia_nuvem(valor)?;
            Some(UsoDeProvedor {
                funcao: e.funcao,
                provedor: provedor.to_lowercase(),
                modelo: rotulo(valor, e.nivel.as_deref()),
            })
        })
        .collect()
}

/// A descrição da função. No Chat, quando o modelo é um programa que trabalha sozinho (Codex, Claude Code), ela
/// diz também como ele age: o acesso que tem e se conversa no Clippit ou no terminal.
pub fn descricao_da_funcao(funcao: &Funcao, valor: &str, acesso: &str, modo: &str) -> String {
    let descricao = funcao.descricao();
    let agente = parse_referencia_nuvem(valor.trim())
        .is_some_and(|(p, _)| p == "cli-codex" || p == "cli-claude");
    if funcao.id != "chat" || !agente {
        return descricao;
    }
    let rotulo_agente = t!(
        "dash.ia.modelo_agente_rotulo",
        acesso = rotulo_acesso_id(acesso),
        modo = rotulo_modo_curto(modo)
    );
    t!(
        "dash.ia.modelo_agente",
        descricao = descricao,
        agente = rotulo_agente
    )
    .into()
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ui::ia_ref::TAREFAS;
    use crate::ui::testes_i18n::com_idioma;
    use serde_json::json;

    fn pt<R>(corpo: impl FnOnce() -> R) -> R {
        com_idioma("pt", corpo)
    }

    fn rapidos() -> HashMap<String, bool> {
        HashMap::from([
            ("cli-claude".to_string(), false),
            ("cli-codex".to_string(), false),
            ("openrouter".to_string(), true),
        ])
    }

    fn dados() -> Value {
        json!({
            "catalogo": [{"arquivo": "qwen-4b.gguf", "nome": "Qwen 3.5 4B"}],
            "locais": [
                {"arquivo": "qwen-4b.gguf", "caminho": "/home/ana/m/qwen-4b.gguf", "mb": 2662, "tipo": "texto"},
                {"arquivo": "pequeno.gguf", "caminho": "/home/ana/m/pequeno.gguf", "mb": 732, "tipo": "texto"},
                {"arquivo": "mmproj-x.gguf", "caminho": "/home/ana/m/mmproj-x.gguf", "mb": 900, "tipo": "visao"},
                {"arquivo": "embed.gguf", "caminho": "/home/ana/m/embed.gguf", "mb": 300, "tipo": "embed"}
            ],
            "escolhidos": {"gpu": "/home/ana/m/qwen-4b.gguf", "cpu": ""}
        })
    }

    fn menu<'a>(
        funcao: &'a Funcao,
        atual: &'a str,
        dados: Option<&'a Value>,
        rapido: &'a HashMap<String, bool>,
        outras: &'a [Outra],
    ) -> Menu<'a> {
        Menu {
            funcao,
            atual,
            casa: "/home/ana",
            dados,
            rapido,
            outras,
            usa_cpu: false,
        }
    }

    #[test]
    fn as_funcoes_sao_as_tarefas_do_backend() {
        let mut daqui: Vec<_> = FUNCOES.iter().map(|f| (f.id, f.chave_modelo)).collect();
        let mut de_la: Vec<_> = TAREFAS.to_vec();
        daqui.sort();
        de_la.sort();
        assert_eq!(daqui, de_la);
        for f in FUNCOES {
            assert_eq!(f.chave_liga, format!("ia_{}", f.id));
            assert_eq!(f.chave_modelo, format!("modelo_{}", f.id));
            assert_eq!(f.chave_esforco(), format!("esforco_{}", f.id));
        }
    }

    #[test]
    fn cada_funcao_tem_titulo_e_descricao_nos_dois_idiomas() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for f in FUNCOES {
                    assert!(!f.titulo().contains("dash.ia"), "{idioma} {}", f.id);
                    assert!(!f.descricao().contains("dash.ia"), "{idioma} {}", f.id);
                    assert!(!f.descricao().is_empty());
                }
            });
        }
    }

    #[test]
    fn o_botao_do_modelo_padrao() {
        pt(|| {
            let r = rotulo("", None);
            assert_eq!(r.modelo, "Padrão");
            assert_eq!(r.origem, "No computador");
            assert_eq!(rotulo("   ", Some("high")), r);
        });
    }

    #[test]
    fn o_botao_de_um_modelo_de_nuvem_tem_o_modelo_em_cima_e_o_programa_embaixo() {
        pt(|| {
            let r = rotulo("cli-claude:claude-haiku-4-5-20251001", None);
            assert_eq!(r.modelo, "claude-haiku-4-5");
            assert_eq!(r.origem, "Claude Code");
            assert_eq!(r.completo, "Claude Code · claude-haiku-4-5-20251001");

            let r = rotulo("cli-claude:claude-opus-4-7", Some("medium"));
            assert_eq!(r.modelo, "claude-opus-4-7");
            assert_eq!(r.origem, "Claude Code · esforço Médio");
            assert_eq!(r.completo, "Claude Code · claude-opus-4-7 · esforço Médio");

            let r = rotulo(
                "openrouter:meta-llama/llama-3.3-70b-instruct:free",
                Some(""),
            );
            assert_eq!(r.modelo, "meta-llama/llama-3.3-70b-instruct:free");
            assert_eq!(r.origem, "OpenRouter");

            let r = rotulo("cli-codex:padrao", Some("high"));
            assert_eq!(r.modelo, "Padrão do programa");
            assert_eq!(r.origem, "Codex · esforço Alto");
        });
    }

    #[test]
    fn o_botao_de_um_arquivo_local_mostra_o_nome_sem_pasta_nem_gguf() {
        pt(|| {
            let r = rotulo("/home/ana/m/Qwen3.5-4B-Q4_K_M.gguf", Some("high"));
            assert_eq!(r.modelo, "Qwen3.5-4B-Q4_K_M");
            // Modelo local não tem esforço, mesmo que sobre um valor guardado.
            assert_eq!(r.origem, "No computador");
            assert_eq!(rotulo("~/m/MAIUSCULO.GGUF", None).modelo, "MAIUSCULO");
        });
    }

    #[test]
    fn a_data_so_sai_do_fim_do_id_quando_e_uma_data() {
        assert_eq!(
            nome_curto_do_modelo("claude-3-5-haiku-20241022"),
            "claude-3-5-haiku"
        );
        assert_eq!(
            nome_curto_do_modelo("gpt-4o-2024-08-06"),
            "gpt-4o-2024-08-06"
        );
        assert_eq!(nome_curto_do_modelo("llama3"), "llama3");
        assert_eq!(nome_curto_do_modelo("-20241022"), "-20241022");
        assert_eq!(nome_curto_do_modelo("gemini-2.5-pro"), "gemini-2.5-pro");
    }

    #[test]
    fn o_menu_sem_dados_ainda_so_oferece_o_padrao_e_o_que_ja_se_sabe() {
        pt(|| {
            let r = rapidos();
            let f = FUNCOES[0];
            let s = secoes(&menu(&f, "", None, &r, &[]));
            assert_eq!(s.len(), 2);
            assert!(s[0].opcoes[0].marcada);
            assert_eq!(s[0].opcoes[0].titulo, "Padrão");
            assert_eq!(
                s[0].opcoes[0].detalhe.as_deref(),
                Some("Usa o modelo padrão do computador")
            );
            // Ainda procurando: a seção do computador não diz "nenhum modelo".
            assert!(s[1].opcoes.is_empty());
            assert_eq!(s[1].vazio, None);
        });
    }

    #[test]
    fn o_menu_lista_so_modelos_de_texto_e_marca_o_padrao() {
        pt(|| {
            let (r, d) = (rapidos(), dados());
            let f = FUNCOES[1];
            let s = secoes(&menu(&f, "", Some(&d), &r, &[]));
            assert_eq!(
                s[0].opcoes[0].detalhe.as_deref(),
                Some("Usa o modelo do computador: qwen-4b")
            );
            let locais = &s[1];
            assert_eq!(locais.titulo.as_deref(), Some("No computador"));
            let nomes: Vec<_> = locais.opcoes.iter().map(|o| o.titulo.as_str()).collect();
            assert_eq!(nomes, ["Qwen 3.5 4B", "pequeno"]);
            assert_eq!(locais.opcoes[0].lateral.as_deref(), Some("2,6 GB"));
            assert_eq!(locais.opcoes[0].detalhe, None);
            assert_eq!(locais.opcoes[0].valor, "/home/ana/m/qwen-4b.gguf");
            assert!(s[0].opcoes[0].marcada);
            assert!(locais.opcoes.iter().all(|o| !o.marcada));
        });
    }

    #[test]
    fn o_padrao_e_o_modelo_do_processador_quando_nao_ha_placa() {
        pt(|| {
            let r = rapidos();
            let os_dois = json!({
                "locais": [],
                "escolhidos": {"gpu": "/m/grande.gguf", "cpu": "/m/pequeno.gguf"}
            });
            let so_placa =
                json!({"locais": [], "escolhidos": {"gpu": "/m/grande.gguf", "cpu": ""}});
            let f = FUNCOES[0];
            let detalhe = |m: &Menu| secoes(m)[0].opcoes[0].detalhe.clone();

            let mut m = menu(&f, "", Some(&os_dois), &r, &[]);
            assert_eq!(
                detalhe(&m).as_deref(),
                Some("Usa o modelo do computador: grande")
            );
            m.usa_cpu = true;
            assert_eq!(
                detalhe(&m).as_deref(),
                Some("Usa o modelo do computador: pequeno")
            );
            // Sem o modelo do processador, vale o da placa (e vice-versa).
            m.dados = Some(&so_placa);
            assert_eq!(
                detalhe(&m).as_deref(),
                Some("Usa o modelo do computador: grande")
            );
        });
    }

    #[test]
    fn o_menu_marca_o_modelo_local_em_uso_mesmo_escrito_com_til() {
        pt(|| {
            let (r, d) = (rapidos(), dados());
            let f = FUNCOES[1];
            let s = secoes(&menu(&f, "~/m/pequeno.gguf", Some(&d), &r, &[]));
            let marcadas: Vec<_> = s
                .iter()
                .flat_map(|s| &s.opcoes)
                .filter(|o| o.marcada)
                .map(|o| o.titulo.as_str())
                .collect();
            assert_eq!(marcadas, ["pequeno"]);
        });
    }

    #[test]
    fn um_arquivo_escolhido_fora_da_lista_entra_marcado_no_computador() {
        pt(|| {
            let (r, d) = (rapidos(), dados());
            let f = FUNCOES[1];
            let s = secoes(&menu(&f, "/mnt/disco/Meu-Modelo.gguf", Some(&d), &r, &[]));
            let primeiro = &s[1].opcoes[0];
            assert_eq!(primeiro.titulo, "Meu-Modelo");
            assert_eq!(primeiro.lateral.as_deref(), Some("Arquivo escolhido"));
            assert!(primeiro.marcada);
            assert!(!s[0].opcoes[0].marcada);
        });
    }

    #[test]
    fn sem_nenhum_modelo_baixado_o_computador_diz_isso() {
        pt(|| {
            let r = rapidos();
            let vazio = json!({"locais": [], "catalogo": [], "escolhidos": {}});
            let f = FUNCOES[0];
            let s = secoes(&menu(&f, "", Some(&vazio), &r, &[]));
            assert_eq!(s[1].vazio.as_deref(), Some("Nenhum modelo baixado ainda"));
            assert_eq!(
                s[0].opcoes[0].detalhe.as_deref(),
                Some("Usa o modelo padrão do computador")
            );
        });
    }

    #[test]
    fn o_modelo_de_nuvem_em_uso_aparece_marcado_na_nuvem() {
        pt(|| {
            let (r, d) = (rapidos(), dados());
            let f = FUNCOES[0];
            let s = secoes(&menu(
                &f,
                "cli-claude:claude-haiku-4-5-20251001",
                Some(&d),
                &r,
                &[],
            ));
            let nuvem = s
                .iter()
                .find(|s| s.titulo.as_deref() == Some("Na nuvem"))
                .unwrap();
            assert_eq!(nuvem.opcoes.len(), 1);
            assert_eq!(nuvem.opcoes[0].titulo, "claude-haiku-4-5");
            assert_eq!(nuvem.opcoes[0].lateral.as_deref(), Some("Claude Code"));
            assert!(nuvem.opcoes[0].marcada);
            assert!(!s[0].opcoes[0].marcada);
            // E nenhum arquivo "escolhido" aparece no lugar do modelo de nuvem.
            assert!(s[1].opcoes.iter().all(|o| !o.marcada));
        });
    }

    #[test]
    fn o_mesmo_de_outra_funcao_leva_o_esforco_e_nao_repete_o_atual() {
        pt(|| {
            let (r, d) = (rapidos(), dados());
            let f = FUNCOES[1];
            let outras = [
                Outra {
                    id: "chat",
                    valor: "openrouter:llama".into(),
                    nivel: Some("high".into()),
                },
                Outra {
                    id: "doutor",
                    valor: "/home/ana/m/pequeno.gguf".into(),
                    nivel: None,
                },
                Outra {
                    id: "assistente",
                    valor: "openrouter:llama".into(),
                    nivel: None,
                },
                // Ela mesma não conta.
                Outra {
                    id: "acoes",
                    valor: "openrouter:outro".into(),
                    nivel: None,
                },
            ];
            let s = secoes(&menu(&f, "", Some(&d), &r, &outras));
            let bloco = s.last().unwrap();
            assert_eq!(bloco.titulo.as_deref(), Some("O mesmo de outra função"));
            assert_eq!(bloco.opcoes.len(), 2);
            assert_eq!(bloco.opcoes[0].titulo, "Mesmo modelo de: Chat com a IA");
            assert_eq!(
                bloco.opcoes[0].detalhe.as_deref(),
                Some("OpenRouter · llama · esforço Alto")
            );
            assert_eq!(bloco.opcoes[0].esforco_de, Some("chat"));
            assert_eq!(bloco.opcoes[0].valor, "openrouter:llama");

            // Quem já usa esse modelo não o vê de novo.
            let s = secoes(&menu(&f, "openrouter:llama", Some(&d), &r, &outras));
            assert!(s
                .iter()
                .all(|s| s.titulo.as_deref() != Some("O mesmo de outra função")));
        });
    }

    #[test]
    fn o_corretor_nao_ve_o_modelo_lento_de_outra_funcao() {
        pt(|| {
            let (r, d) = (rapidos(), dados());
            let f = FUNCOES[3];
            let outras = [
                Outra {
                    id: "chat",
                    valor: "cli-claude:padrao".into(),
                    nivel: None,
                },
                Outra {
                    id: "acoes",
                    valor: "openrouter:llama".into(),
                    nivel: None,
                },
            ];
            let s = secoes(&menu(&f, "", Some(&d), &r, &outras));
            let bloco = s.last().unwrap();
            assert_eq!(bloco.opcoes.len(), 1);
            assert_eq!(bloco.opcoes[0].esforco_de, Some("acoes"));
        });
    }

    #[test]
    fn avisa_quando_o_modelo_e_de_nuvem_e_a_nuvem_esta_desligada() {
        pt(|| {
            let r = rapidos();
            let a = aviso(&FUNCOES[0], "cli-claude:claude-haiku-4-5", false, &r, true).unwrap();
            assert_eq!(a.acao(), AcaoDoAviso::LigarNuvem);
            assert_eq!(a.titulo(), "A nuvem está desligada");
            assert_eq!(
                a.descricao(),
                "Claude Code · claude-haiku-4-5 só responde com a nuvem ligada."
            );
            assert_eq!(a.rotulo_da_acao(), "Ligar…");
            // Com a nuvem ligada não há o que avisar, e um modelo local nunca avisa.
            assert_eq!(aviso(&FUNCOES[0], "cli-claude:x", true, &r, true), None);
            assert_eq!(aviso(&FUNCOES[0], "", false, &r, true), None);
            assert_eq!(
                aviso(&FUNCOES[0], "/home/ana/m.gguf", false, &r, true),
                None
            );
        });
    }

    #[test]
    fn avisa_quando_o_corretor_usa_um_programa_lento_e_diz_quem_corrige_no_lugar() {
        pt(|| {
            let r = rapidos();
            let corretor = FUNCOES[3];
            let com = aviso(&corretor, "cli-codex:padrao", true, &r, true).unwrap();
            assert_eq!(com.acao(), AcaoDoAviso::TrocarModelo);
            assert_eq!(com.titulo(), "Lento demais para o Corretor");
            assert!(com.descricao().contains("O Codex leva vários segundos"));
            assert!(com.descricao().contains("usa o modelo do seu computador"));
            let sem = aviso(&corretor, "cli-codex:padrao", true, &r, false).unwrap();
            assert!(sem.descricao().contains("usa o dicionário"));
            // Rápido, ou em outra função, não é problema.
            assert_eq!(aviso(&corretor, "openrouter:llama", true, &r, true), None);
            assert_eq!(aviso(&FUNCOES[0], "cli-codex:padrao", true, &r, true), None);
            // Com a nuvem desligada o aviso que importa é o da nuvem.
            let nuvem = aviso(&corretor, "cli-codex:padrao", false, &r, true).unwrap();
            assert_eq!(nuvem.acao(), AcaoDoAviso::LigarNuvem);
        });
    }

    #[test]
    fn so_o_chat_com_um_agente_conta_como_ele_age() {
        pt(|| {
            let chat = FUNCOES[0];
            assert_eq!(
                descricao_da_funcao(&chat, "", "perguntar", "conversa"),
                chat.descricao()
            );
            assert_eq!(
                descricao_da_funcao(&chat, "openrouter:llama", "perguntar", "conversa"),
                chat.descricao()
            );
            let com_agente =
                descricao_da_funcao(&chat, "cli-claude:padrao", "perguntar", "conversa");
            assert!(com_agente.starts_with(&chat.descricao()));
            assert!(com_agente.contains("Agente · "));
            assert!(com_agente.ends_with("Conversa no Clippit"));
            // Em outra função o programa só responde texto.
            let acoes = FUNCOES[1];
            assert_eq!(
                descricao_da_funcao(&acoes, "cli-claude:padrao", "perguntar", "conversa"),
                acoes.descricao()
            );
        });
    }

    fn escolha(id: &str, valor: &str, ligada: bool) -> Escolha {
        Escolha {
            funcao: *FUNCOES.iter().find(|f| f.id == id).unwrap(),
            ligada,
            valor: valor.to_string(),
            nivel: None,
        }
    }

    #[test]
    fn so_as_funcoes_ligadas_com_modelo_de_provedor_contam() {
        pt(|| {
            let usos = usos_de_provedor(&[
                escolha("chat", "cli-claude:claude-haiku-4-5-20251001", true),
                escolha("acoes", "/home/ana/m/qwen-4b.gguf", true),
                escolha("assistente", "", true),
                escolha(
                    "corretor",
                    "openrouter:meta-llama/llama-3.3-70b-instruct:free",
                    false,
                ),
                escolha(
                    "doutor",
                    "OpenRouter:meta-llama/llama-3.3-70b-instruct:free",
                    true,
                ),
            ]);
            let ids: Vec<_> = usos.iter().map(|u| u.funcao.id).collect();
            assert_eq!(ids, ["chat", "doutor"]);
            assert_eq!(usos[0].provedor, "cli-claude");
            assert_eq!(usos[0].modelo.modelo, "claude-haiku-4-5");
            assert_eq!(usos[1].provedor, "openrouter");
        });
    }

    #[test]
    fn o_esforco_guardado_entra_no_rotulo_do_provedor() {
        pt(|| {
            let mut e = escolha("chat", "cli-claude:claude-haiku-4-5", true);
            e.nivel = Some("medium".into());
            let usos = usos_de_provedor(&[e]);
            assert_eq!(usos.len(), 1);
            assert!(
                usos[0].modelo.origem.contains("esforço"),
                "{:?}",
                usos[0].modelo
            );
        });
    }

    #[test]
    fn sem_nenhuma_funcao_em_provedor_a_lista_fica_vazia() {
        assert!(usos_de_provedor(&[escolha("chat", "", true)]).is_empty());
        assert!(usos_de_provedor(&[]).is_empty());
    }
}
