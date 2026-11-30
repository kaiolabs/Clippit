use super::model::ArquivoRegras;
use super::MotorRegras;
use crate::privacy::{criar_pasta_privada, escrever_arquivo_privado};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Caminho padrão `~/.config/clippit/regras.toml` (respeita `XDG_CONFIG_HOME`).
pub fn arquivo_regras_path() -> PathBuf {
    let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push("clippit");
    path.push("regras.toml");
    path
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RulesFileStamp {
    Missing,
    Present { modified: SystemTime, len: u64 },
}

impl RulesFileStamp {
    pub fn from_path(path: &Path) -> Self {
        match std::fs::metadata(path) {
            Ok(meta) => Self::Present {
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                len: meta.len(),
            },
            Err(_) => Self::Missing,
        }
    }
}

pub fn carregar_arquivo(path: &Path) -> (MotorRegras, Vec<String>) {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return (MotorRegras::vazio(), vec![]),
    };
    carregar_de_string(&raw)
}

pub fn carregar_de_string(raw: &str) -> (MotorRegras, Vec<String>) {
    match toml::from_str::<ArquivoRegras>(raw) {
        Ok(arq) => MotorRegras::from_arquivo(arq),
        Err(e) => (
            MotorRegras::vazio(),
            vec![format!("Arquivo de regras inválido: {e}")],
        ),
    }
}

pub fn gravar_arquivo(path: &Path, arq: &ArquivoRegras) -> Result<()> {
    if let Some(parent) = path.parent() {
        criar_pasta_privada(parent).context("Não consegui criar pasta de config")?;
    }
    let contents = toml::to_string_pretty(arq).context("Falha ao serializar regras")?;
    let tmp = path.with_extension("toml.tmp");
    escrever_arquivo_privado(&tmp, contents.as_bytes()).context("Falha ao gravar regras")?;
    std::fs::rename(&tmp, path).context("Falha ao finalizar gravação de regras")?;
    Ok(())
}

pub fn ler_arquivo(path: &Path) -> Result<ArquivoRegras> {
    let contents = std::fs::read_to_string(path).context("Falha ao ler regras.toml")?;
    toml::from_str(&contents).context("Falha ao interpretar regras.toml")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeituraRegras {
    Ausente,
    Ok(ArquivoRegras),
    ErroLeitura(String),
    ErroParse(String),
}

pub fn tentar_ler(path: &Path) -> LeituraRegras {
    if !path.exists() {
        return LeituraRegras::Ausente;
    }
    let contents = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return LeituraRegras::ErroLeitura(e.to_string()),
    };
    match toml::from_str::<ArquivoRegras>(&contents) {
        Ok(arq) => LeituraRegras::Ok(arq),
        Err(e) => LeituraRegras::ErroParse(e.to_string()),
    }
}
