//! Texto que não pode vazar: senha do cofre ou conteúdo de um segredo.

use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroize;

/// Texto sensível. Diferenças para uma `String` comum:
///
/// - `Debug` nunca mostra o valor (um `{:?}` esquecido num log não vaza a senha);
/// - a memória é zerada quando o valor sai de escopo;
/// - não implementa `Display` nem `PartialEq` (nada de comparar ou imprimir por descuido).
///
/// Na rede/JSON ele é uma string comum (`#[serde(transparent)]`). A limpeza da memória é de melhor esforço:
/// cópias feitas pelo `serde`, pelo alocador ou pelo sistema (swap, dump de memória) não são rastreadas.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(valor: impl Into<String>) -> Self {
        Self(valor.into())
    }

    /// O texto de verdade. Use só no ponto em que ele é realmente necessário.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<oculto>)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl From<String> for Secret {
    fn from(valor: String) -> Self {
        Self(valor)
    }
}

impl From<&str> for Secret {
    fn from(valor: &str) -> Self {
        Self(valor.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_nunca_mostra_o_valor() {
        let s = Secret::new("minha-senha-super-secreta");
        let texto = format!("{:?}", s);
        assert!(!texto.contains("senha"), "o Debug vazou o valor: {texto}");
        assert_eq!(texto, "Secret(<oculto>)");
    }

    #[test]
    fn debug_de_estruturas_que_contem_o_segredo_tambem_e_oculto() {
        #[derive(Debug)]
        struct Pedido {
            #[allow(dead_code)]
            senha: Secret,
        }
        let p = Pedido {
            senha: Secret::new("valor-que-nao-pode-aparecer"),
        };
        assert!(!format!("{:?}", p).contains("valor-que-nao-pode-aparecer"));
        assert!(!format!("{:#?}", p).contains("valor-que-nao-pode-aparecer"));
    }

    #[test]
    fn na_rede_e_uma_string_comum() {
        let s = Secret::new("abc");
        assert_eq!(serde_json::to_string(&s).unwrap(), "\"abc\"");
        let volta: Secret = serde_json::from_str("\"xyz\"").unwrap();
        assert_eq!(volta.expose(), "xyz");
    }

    #[test]
    fn zerar_apaga_o_conteudo() {
        let mut s = String::from("segredo");
        s.zeroize();
        assert!(s.is_empty());
    }
}
