//! A resposta de uma pergunta sobre a imagem (`clippit-correct --ver-imagem`).

use super::{Destino, ErroIa};
use rust_i18n::t;
use serde::Deserialize;

/// Como o modelo olhou a imagem.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modo {
    /// O modelo viu a imagem.
    #[default]
    Visao,
    /// O modelo respondeu só pelo texto lido da imagem (OCR).
    Texto,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Resposta {
    pub resposta: String,
    #[serde(default)]
    pub modo: Modo,
    #[serde(default)]
    pub destino: Option<Destino>,
}

impl Resposta {
    pub fn de_json(json: &str) -> Result<Self, ErroIa> {
        let resposta: Self =
            serde_json::from_str(json.trim()).map_err(|_| ErroIa::RespostaInvalida)?;
        if resposta.resposta.trim().is_empty() {
            return Err(ErroIa::Falhou(
                t!("captura.ia_erro_resposta_vazia").into_owned(),
            ));
        }
        Ok(resposta)
    }

    /// Quem respondeu e como, para a linha pequena embaixo da resposta.
    pub fn origem(&self) -> String {
        let como = match self.modo {
            Modo::Visao => t!("captura.ia_origem_visao"),
            Modo::Texto => t!("captura.ia_origem_texto"),
        };
        match &self.destino {
            Some(destino) => format!("{} · {como}", destino.rotulo()),
            None => como.into_owned(),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_a_resposta_com_visao_e_destino() {
        let r = Resposta::de_json(
            r#"{"resposta": "Uma tela de erro do Python.", "modo": "visao",
                "destino": {"pode_enviar": true, "local": true, "provedor": "IA local", "modelo": "Qwen"}}"#,
        )
        .unwrap();
        assert_eq!(r.resposta, "Uma tela de erro do Python.");
        assert_eq!(r.modo, Modo::Visao);
        assert!(r.destino.unwrap().local);
    }

    #[test]
    fn modo_texto_e_destino_ausente() {
        let r = Resposta::de_json(r#"{"resposta": "ok", "modo": "texto"}"#).unwrap();
        assert_eq!(r.modo, Modo::Texto);
        assert_eq!(r.destino, None);
    }

    #[test]
    fn sem_modo_assume_visao_e_aceita_espacos_em_volta() {
        let r = Resposta::de_json("\n  {\"resposta\": \"x\"}  \n").unwrap();
        assert_eq!(r.modo, Modo::Visao);
    }

    #[test]
    fn resposta_vazia_ou_json_ruim_sao_erros() {
        assert!(matches!(
            Resposta::de_json(r#"{"resposta": "   "}"#),
            Err(ErroIa::Falhou(_))
        ));
        for json in [
            "",
            "texto solto",
            "{}",
            r#"{"resposta": 3}"#,
            r#"{"resposta":"a","modo":"voz"}"#,
        ] {
            assert_eq!(
                Resposta::de_json(json),
                Err(ErroIa::RespostaInvalida),
                "{json:?}"
            );
        }
    }

    #[test]
    fn origem_diz_quem_respondeu_e_como() {
        let com_destino = Resposta {
            resposta: "x".into(),
            modo: Modo::Texto,
            destino: Some(Destino {
                nuvem: true,
                provedor: "OpenAI".into(),
                modelo: "gpt-5.1".into(),
                ..Destino::default()
            }),
        };
        let origem = com_destino.origem();
        assert!(
            origem.contains("OpenAI") && origem.contains("gpt-5.1"),
            "{origem}"
        );
        let sem_destino = Resposta {
            destino: None,
            modo: Modo::Visao,
            ..com_destino.clone()
        };
        assert!(!sem_destino.origem().is_empty());
        assert_ne!(sem_destino.origem(), origem);
        let so_texto = Resposta {
            destino: None,
            ..com_destino
        };
        assert_ne!(
            so_texto.origem(),
            sem_destino.origem(),
            "visão e texto se distinguem"
        );
    }
}
