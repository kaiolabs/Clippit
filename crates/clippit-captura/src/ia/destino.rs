//! Para onde uma pergunta sobre a imagem vai (IA local ou nuvem) e se ela pode ir. É o que a pessoa lê antes
//! de enviar: o `clippit-correct --ver-imagem-destino` só olha a configuração, sem subir modelo nem falar
//! com a nuvem.

use super::ErroIa;
use rust_i18n::t;
use serde::{Deserialize, Deserializer};

/// `null` do JSON vira texto vazio.
fn nulo_vira_vazio<'de, D: Deserializer<'de>>(entrada: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(entrada)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Destino {
    /// Falso quando algo impede o envio (IA desligada, nuvem desligada, modelo mal configurado).
    pub pode_enviar: bool,
    /// O motivo de `pode_enviar` ser falso, já em linguagem de gente.
    #[serde(default, deserialize_with = "nulo_vira_vazio")]
    pub aviso: String,
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub nuvem: bool,
    /// O nome que a tela mostra ("IA local", "OpenAI").
    #[serde(default, deserialize_with = "nulo_vira_vazio")]
    pub provedor: String,
    #[serde(default, deserialize_with = "nulo_vira_vazio")]
    pub modelo: String,
    /// O modelo escolhido deve enxergar a imagem.
    #[serde(default)]
    pub visao: bool,
    /// O Tesseract está instalado (reserva para quem não enxerga).
    #[serde(default)]
    pub ocr: bool,
}

/// `/home/ana/.local/share/Qwen3.5-4B-Q4_K_M.gguf` → `Qwen3.5-4B-Q4_K_M`; sem modelo ou `padrao` → "modelo padrão".
fn nome_do_modelo(modelo: &str) -> String {
    let nome = modelo.trim().rsplit('/').next().unwrap_or_default();
    let nome = nome.strip_suffix(".gguf").unwrap_or(nome);
    if nome.is_empty() || nome == "padrao" {
        t!("captura.ia_modelo_padrao").into_owned()
    } else {
        nome.to_string()
    }
}

impl Destino {
    pub fn de_json(json: &str) -> Result<Self, ErroIa> {
        serde_json::from_str(json.trim()).map_err(|_| ErroIa::RespostaInvalida)
    }

    /// O destino numa linha: "Local · Qwen3.5-4B" ou "Nuvem · OpenAI · gpt-5.1".
    pub fn rotulo(&self) -> String {
        if self.nuvem {
            if self.provedor.trim().is_empty() {
                return t!("captura.ia_destino_nuvem_curto").into_owned();
            }
            return t!(
                "captura.ia_destino_nuvem",
                provedor = self.provedor.trim(),
                modelo = nome_do_modelo(&self.modelo)
            )
            .into_owned();
        }
        if self.modelo.trim().is_empty() {
            return t!("captura.ia_destino_local_curto").into_owned();
        }
        t!(
            "captura.ia_destino_local",
            modelo = nome_do_modelo(&self.modelo)
        )
        .into_owned()
    }

    /// Como o modelo escolhido vai olhar a imagem.
    pub fn como_responde(&self) -> String {
        match (self.visao, self.ocr) {
            (true, _) => t!("captura.ia_responde_visao"),
            (false, true) => t!("captura.ia_responde_ocr"),
            (false, false) => t!("captura.ia_responde_nada"),
        }
        .into_owned()
    }

    /// O que a pessoa precisa saber antes de enviar para fora do computador. Só existe na nuvem.
    pub fn aviso_de_privacidade(&self) -> Option<String> {
        self.nuvem.then(|| {
            t!(
                "captura.ia_aviso_nuvem",
                provedor = if self.provedor.trim().is_empty() {
                    t!("captura.ia_provedor_desconhecido").into_owned()
                } else {
                    self.provedor.trim().to_string()
                }
            )
            .into_owned()
        })
    }

    /// Nem enxerga imagens nem tem o Tesseract: a pergunta não teria sobre o que responder.
    pub fn sem_como_ler(&self) -> bool {
        !self.visao && !self.ocr
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const LOCAL: &str = r#"{"pode_enviar": true, "aviso": "", "local": true, "nuvem": false,
        "provedor": "IA local", "modelo": "/home/ana/.local/share/clippit/Qwen3.5-4B-Q4_K_M.gguf",
        "visao": true, "ocr": true}"#;
    const NUVEM: &str = r#"{"pode_enviar": true, "aviso": "", "local": false, "nuvem": true,
        "provedor": "OpenAI", "modelo": "gpt-5.1", "visao": true, "ocr": false}"#;
    const NUVEM_DESLIGADA: &str = r#"{"pode_enviar": false,
        "aviso": "A nuvem está desligada. Ligue em Configurações → Provedores de IA.",
        "local": false, "nuvem": true, "provedor": "OpenAI", "modelo": "padrao",
        "visao": true, "ocr": true}"#;

    #[test]
    fn le_o_json_do_clippit_correct() {
        let d = Destino::de_json(LOCAL).unwrap();
        assert!(d.pode_enviar && d.local && !d.nuvem && d.visao && d.ocr);
        assert_eq!(d.provedor, "IA local");
        let n = Destino::de_json(NUVEM_DESLIGADA).unwrap();
        assert!(!n.pode_enviar && n.nuvem);
        assert!(n.aviso.contains("desligada"));
    }

    #[test]
    fn campos_que_faltam_ou_vem_nulos_nao_quebram() {
        let d =
            Destino::de_json(r#"{"pode_enviar": false, "aviso": null, "provedor": null}"#).unwrap();
        assert_eq!(d.aviso, "");
        assert_eq!(d.provedor, "");
        assert!(!d.local && !d.nuvem && !d.visao && !d.ocr);
    }

    #[test]
    fn sem_o_pode_enviar_ou_com_lixo_e_resposta_invalida() {
        for json in ["", "não é json", "{}", r#"{"pode_enviar": "sim"}"#, "[]"] {
            assert_eq!(
                Destino::de_json(json),
                Err(ErroIa::RespostaInvalida),
                "{json:?}"
            );
        }
    }

    #[test]
    fn rotulo_local_mostra_so_o_nome_do_modelo() {
        let r = Destino::de_json(LOCAL).unwrap().rotulo();
        assert!(r.contains("Qwen3.5-4B-Q4_K_M"), "{r}");
        assert!(!r.contains(".gguf") && !r.contains("/home"), "{r}");
        assert!(!r.contains("OpenAI"));
    }

    #[test]
    fn rotulo_da_nuvem_diz_quem_recebe() {
        let r = Destino::de_json(NUVEM).unwrap().rotulo();
        assert!(r.contains("OpenAI") && r.contains("gpt-5.1"), "{r}");
        let padrao = Destino::de_json(NUVEM_DESLIGADA).unwrap().rotulo();
        assert!(padrao.contains("OpenAI"), "{padrao}");
        assert!(!padrao.contains("padrao"), "{padrao}");
    }

    #[test]
    fn rotulo_sem_provedor_nem_modelo_ainda_diz_onde() {
        let nuvem = Destino {
            nuvem: true,
            ..Destino::default()
        };
        assert!(!nuvem.rotulo().is_empty());
        let local = Destino {
            local: true,
            ..Destino::default()
        };
        assert!(!local.rotulo().is_empty());
        assert_ne!(nuvem.rotulo(), local.rotulo());
    }

    #[test]
    fn so_a_nuvem_leva_aviso_de_privacidade() {
        assert_eq!(
            Destino::de_json(LOCAL).unwrap().aviso_de_privacidade(),
            None
        );
        let aviso = Destino::de_json(NUVEM)
            .unwrap()
            .aviso_de_privacidade()
            .unwrap();
        assert!(aviso.contains("OpenAI"), "{aviso}");
    }

    #[test]
    fn como_responde_distingue_visao_texto_e_nada() {
        let visao = Destino::de_json(LOCAL).unwrap();
        let texto = Destino {
            visao: false,
            ..visao.clone()
        };
        let nada = Destino {
            visao: false,
            ocr: false,
            ..visao.clone()
        };
        let frases = [
            visao.como_responde(),
            texto.como_responde(),
            nada.como_responde(),
        ];
        assert_ne!(frases[0], frases[1]);
        assert_ne!(frases[1], frases[2]);
        assert!(!visao.sem_como_ler() && !texto.sem_como_ler() && nada.sem_como_ler());
    }

    #[test]
    fn nome_do_modelo_tira_pasta_e_extensao() {
        assert_eq!(nome_do_modelo("/a/b/Modelo-7B.gguf"), "Modelo-7B");
        assert_eq!(nome_do_modelo("Modelo-7B.gguf"), "Modelo-7B");
        assert_eq!(nome_do_modelo("gpt-5.1"), "gpt-5.1");
        assert_eq!(nome_do_modelo(""), nome_do_modelo("padrao"));
        assert_ne!(nome_do_modelo("padrao"), "padrao");
    }
}
