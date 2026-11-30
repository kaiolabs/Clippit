use serde::{Deserialize, Serialize};

pub const MAX_REGRAS: usize = 100;
pub const MAX_REGEX_CHARS: usize = 500;
pub const MAX_TEXTO_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ArquivoRegras {
    #[serde(default)]
    pub regra: Vec<RegraToml>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegraToml {
    pub nome: String,
    #[serde(default = "default_true")]
    pub ativa: bool,
    #[serde(default)]
    pub reescrever: bool,
    #[serde(default)]
    pub quando: QuandoToml,
    #[serde(default)]
    pub fazer: Vec<FazerToml>,
    /// Usado quando `fazer` contém apenas `"substituir"`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub de: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub para: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuandoToml {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tipo: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub contem: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub regex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum FazerToml {
    Nome(String),
    Tabela {
        acao: String,
        #[serde(default)]
        de: String,
        #[serde(default)]
        para: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    Ignorar,
    LimparUrl,
    Aparar,
    Substituir,
    Fixar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoConteudo {
    Texto,
    Url,
    Email,
    Cor,
    Codigo,
    Caminho,
}

impl TipoConteudo {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" => None,
            "texto" => Some(Self::Texto),
            "url" => Some(Self::Url),
            "email" => Some(Self::Email),
            "cor" => Some(Self::Cor),
            "codigo" | "código" => Some(Self::Codigo),
            "caminho" => Some(Self::Caminho),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Texto => "texto",
            Self::Url => "url",
            Self::Email => "email",
            Self::Cor => "cor",
            Self::Codigo => "codigo",
            Self::Caminho => "caminho",
        }
    }
}

/// Exemplos prontos, sempre desligados (contrato do painel).
pub fn sugestoes_desligadas() -> ArquivoRegras {
    ArquivoRegras {
        regra: vec![
            RegraToml {
                nome: "Limpar links de rastreamento".into(),
                ativa: false,
                reescrever: false,
                quando: QuandoToml {
                    tipo: "url".into(),
                    ..QuandoToml::default()
                },
                fazer: vec![FazerToml::Nome("limpar_url".into())],
                de: String::new(),
                para: String::new(),
            },
            RegraToml {
                nome: "Aparar espaços nas pontas".into(),
                ativa: false,
                reescrever: false,
                quando: QuandoToml::default(),
                fazer: vec![FazerToml::Nome("aparar".into())],
                de: String::new(),
                para: String::new(),
            },
        ],
    }
}
