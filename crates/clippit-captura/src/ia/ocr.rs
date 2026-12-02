//! O texto da imagem com a posição de cada palavra (`clippit-correct --ocr-caixas`). Todas as medidas são
//! em pixels da imagem que foi lida.

use super::ErroIa;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Palavra {
    pub texto: String,
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
    /// De 0 a 100, como o Tesseract informa.
    #[serde(default)]
    pub confianca: f64,
}

/// Uma linha de texto: as palavras que o Tesseract colocou juntas.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Linha {
    #[serde(default)]
    pub texto: String,
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
    #[serde(default)]
    pub palavras: Vec<Palavra>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Caixas {
    /// O tamanho da imagem lida.
    #[serde(default)]
    pub largura: f64,
    #[serde(default)]
    pub altura: f64,
    #[serde(default)]
    pub linhas: Vec<Linha>,
}

impl Caixas {
    pub fn de_json(json: &str) -> Result<Self, ErroIa> {
        let valor: serde_json::Value =
            serde_json::from_str(json.trim()).map_err(|_| ErroIa::RespostaInvalida)?;
        // O serde aceitaria uma lista vazia (`[]`) como uma struct em que tudo tem valor padrão.
        if !valor.is_object() {
            return Err(ErroIa::RespostaInvalida);
        }
        serde_json::from_value(valor).map_err(|_| ErroIa::RespostaInvalida)
    }

    pub fn sem_texto(&self) -> bool {
        self.linhas.iter().all(|l| l.palavras.is_empty())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_json_do_clippit_correct() {
        let c = Caixas::de_json(
            r#"{"largura": 400, "altura": 120, "linhas": [
                {"texto": "Olá mundo", "x": 10, "y": 20, "largura": 90.5, "altura": 14,
                 "palavras": [
                   {"texto": "Olá", "x": 10, "y": 20, "largura": 30, "altura": 14, "confianca": 96.5},
                   {"texto": "mundo", "x": 46, "y": 20, "largura": 54.5, "altura": 14, "confianca": 91}
                 ]}]}"#,
        )
        .unwrap();
        assert_eq!((c.largura, c.altura), (400.0, 120.0));
        assert_eq!(c.linhas.len(), 1);
        assert_eq!(c.linhas[0].palavras[1].texto, "mundo");
        assert_eq!(c.linhas[0].palavras[1].confianca, 91.0);
        assert!(!c.sem_texto());
    }

    #[test]
    fn imagem_sem_texto_e_valida_e_vazia() {
        let c = Caixas::de_json(r#"{"largura": 50, "altura": 50, "linhas": []}"#).unwrap();
        assert!(c.sem_texto());
        assert!(Caixas::de_json("{}").unwrap().sem_texto());
    }

    #[test]
    fn linha_sem_palavras_conta_como_sem_texto() {
        let c = Caixas::de_json(
            r#"{"linhas": [{"texto": "", "x": 0, "y": 0, "largura": 1, "altura": 1}]}"#,
        )
        .unwrap();
        assert!(c.sem_texto());
    }

    #[test]
    fn json_estranho_e_resposta_invalida() {
        for json in [
            "",
            "erro: sem tesseract",
            "[]",
            r#"{"linhas": "x"}"#,
            r#"{"linhas":[{"x":1}]}"#,
        ] {
            assert_eq!(
                Caixas::de_json(json),
                Err(ErroIa::RespostaInvalida),
                "{json:?}"
            );
        }
    }
}
