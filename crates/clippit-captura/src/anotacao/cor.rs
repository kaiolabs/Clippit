//! Cores das anotações: oito bits por canal, texto `#rrggbb` e a paleta da barra de ferramentas.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

pub const VERMELHO: Cor = Cor::rgb(0xff, 0x3b, 0x30);
pub const AMARELO: Cor = Cor::rgb(0xff, 0xd6, 0x0a);
pub const BRANCO: Cor = Cor::rgb(0xff, 0xff, 0xff);
pub const PRETO: Cor = Cor::rgb(0x00, 0x00, 0x00);

/// As cores oferecidas na barra (duas fileiras de seis). A primeira é a padrão.
pub const PALETA: [Cor; 12] = [
    VERMELHO,
    Cor::rgb(0xff, 0x95, 0x00),
    AMARELO,
    Cor::rgb(0x34, 0xc7, 0x59),
    Cor::rgb(0x00, 0xc7, 0xbe),
    Cor::rgb(0x4c, 0x9d, 0xff),
    Cor::rgb(0xaf, 0x52, 0xde),
    Cor::rgb(0xff, 0x2d, 0x92),
    BRANCO,
    Cor::rgb(0xae, 0xae, 0xb2),
    Cor::rgb(0x48, 0x48, 0x4a),
    PRETO,
];

impl Cor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// A mesma cor com outra opacidade (0 a 1).
    pub fn com_alfa(self, alfa: f64) -> Self {
        Self {
            a: (alfa.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }

    /// Canais de 0 a 1 (sem pré-multiplicar), do jeito que o cairo pede.
    pub fn cairo(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
            f64::from(self.a) / 255.0,
        )
    }

    /// `#rrggbb`, ou `#rrggbbaa` quando a cor não é opaca.
    pub fn hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    /// Lê `#rgb`, `#rrggbb` ou `#rrggbbaa`, com ou sem o `#`, em maiúsculas ou minúsculas.
    pub fn de_hex(texto: &str) -> Option<Self> {
        let limpo = texto.trim().trim_start_matches('#');
        if !limpo.is_ascii() || !limpo.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let par = |i: usize| u8::from_str_radix(&limpo[i..i + 2], 16).ok();
        let dobro = |i: usize| u8::from_str_radix(&limpo[i..=i], 16).ok().map(|v| v * 17);
        match limpo.len() {
            3 => Some(Self::rgb(dobro(0)?, dobro(1)?, dobro(2)?)),
            6 => Some(Self::rgb(par(0)?, par(2)?, par(4)?)),
            8 => Some(Self {
                r: par(0)?,
                g: par(2)?,
                b: par(4)?,
                a: par(6)?,
            }),
            _ => None,
        }
    }

    /// Luminância relativa (0 escuro, 1 claro), pela fórmula do WCAG.
    pub fn luminancia(self) -> f64 {
        let linear = |c: u8| {
            let v = f64::from(c) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Branco ou preto, o que ficar mais legível por cima desta cor. O corte fica um pouco acima do ponto
    /// de melhor razão de contraste (0,18): branco sobre vermelho, rosa e roxo lê melhor do que a conta
    /// indica, e preto sobre azul-claro, verde e laranja também.
    pub fn contraste(self) -> Self {
        if self.luminancia() > 0.3 {
            PRETO
        } else {
            BRANCO
        }
    }
}

impl Serialize for Cor {
    fn serialize<S: Serializer>(&self, saida: S) -> Result<S::Ok, S::Error> {
        saida.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Cor {
    fn deserialize<D: Deserializer<'de>>(entrada: D) -> Result<Self, D::Error> {
        let texto = String::deserialize(entrada)?;
        Cor::de_hex(&texto).ok_or_else(|| de::Error::custom(format!("cor inválida: {texto:?}")))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn hex_vai_e_volta() {
        for cor in PALETA {
            assert_eq!(Cor::de_hex(&cor.hex()), Some(cor));
        }
        assert_eq!(VERMELHO.hex(), "#ff3b30");
        assert_eq!(VERMELHO.com_alfa(0.5).hex(), "#ff3b3080");
        assert_eq!(Cor::de_hex("#ff3b3080"), Some(VERMELHO.com_alfa(0.5)));
    }

    #[test]
    fn hex_aceita_variacoes_e_recusa_lixo() {
        assert_eq!(Cor::de_hex("F00"), Some(Cor::rgb(255, 0, 0)));
        assert_eq!(Cor::de_hex("  #00FF7f "), Some(Cor::rgb(0, 255, 127)));
        for ruim in [
            "", "#", "#12", "#12345", "#1234567", "#gg0000", "ação", "#ff 000",
        ] {
            assert_eq!(Cor::de_hex(ruim), None, "{ruim:?} devia ser recusado");
        }
    }

    #[test]
    fn contraste_escolhe_o_que_se_le() {
        assert_eq!(BRANCO.contraste(), PRETO);
        assert_eq!(AMARELO.contraste(), PRETO);
        assert_eq!(PRETO.contraste(), BRANCO);
        assert_eq!(VERMELHO.contraste(), BRANCO);
        assert_eq!(Cor::rgb(0x4c, 0x9d, 0xff).contraste(), PRETO);
    }

    #[test]
    fn json_usa_o_texto_hex() {
        let json = serde_json::to_string(&AMARELO).unwrap();
        assert_eq!(json, "\"#ffd60a\"");
        assert_eq!(serde_json::from_str::<Cor>(&json).unwrap(), AMARELO);
        assert!(serde_json::from_str::<Cor>("\"azul\"").is_err());
    }

    #[test]
    fn paleta_nao_repete_cor() {
        for (i, a) in PALETA.iter().enumerate() {
            for b in &PALETA[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
