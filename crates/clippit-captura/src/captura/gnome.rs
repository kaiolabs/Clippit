//! Captura pelo GNOME Shell, via a extensão do Clippit.
//!
//! A extensão exporta `com.clippit.Lancador.Capturar(dir: s) -> s`. Ela fotografa cada monitor por dentro do
//! Shell (que não pede permissão a ele mesmo), grava um PNG por monitor em `dir` e devolve um JSON:
//! `[{"x":0,"y":0,"largura":1920,"altura":1080,"escala":1,"arquivo":"/…/mon0.png"}]`.

use super::imagem::carregar_png;
use super::{InfoMonitor, PastaTemp};
use crate::geometria::Retangulo;
use crate::tempo;
use anyhow::{anyhow, Context, Result};
use gtk::gio;
use gtk::prelude::*;
use serde::Deserialize;
use std::path::PathBuf;

const NOME: &str = "com.clippit.Lancador";
const CAMINHO: &str = "/com/clippit/Lancador";
const INTERFACE: &str = "com.clippit.Lancador";
/// A captura de vários monitores em tela grande demora; mais que isso é a extensão travada.
const LIMITE_MS: i32 = 15_000;
/// Diferença (px) tolerada ao casar um monitor do GTK com um item do manifesto.
const TOLERANCIA: f64 = 1.0;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ItemManifesto {
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
    #[serde(default)]
    pub escala: f64,
    pub arquivo: PathBuf,
}

impl ItemManifesto {
    fn geometria(&self) -> Retangulo {
        Retangulo::novo(self.x, self.y, self.largura, self.altura)
    }
}

pub fn ler_manifesto(json: &str) -> Result<Vec<ItemManifesto>> {
    let itens: Vec<ItemManifesto> =
        serde_json::from_str(json).context("a extensão devolveu um manifesto ilegível")?;
    if itens.is_empty() {
        return Err(anyhow!("a extensão não fotografou nenhum monitor"));
    }
    Ok(itens)
}

fn parecidos(a: &Retangulo, b: &Retangulo) -> bool {
    (a.x - b.x).abs() <= TOLERANCIA
        && (a.y - b.y).abs() <= TOLERANCIA
        && (a.largura - b.largura).abs() <= TOLERANCIA
        && (a.altura - b.altura).abs() <= TOLERANCIA
}

/// Para cada monitor, o item do manifesto que tem a mesma geometria. Se a geometria não bater em nenhum
/// mas os dois lados têm a mesma quantidade, vale a ordem.
pub fn casar(monitores: &[InfoMonitor], itens: &[ItemManifesto]) -> Result<Vec<usize>> {
    monitores
        .iter()
        .enumerate()
        .map(|(i, monitor)| {
            itens
                .iter()
                .position(|item| parecidos(&monitor.geometria, &item.geometria()))
                .or_else(|| (itens.len() == monitores.len()).then_some(i))
                .ok_or_else(|| {
                    anyhow!(
                        "nenhuma imagem da extensão combina com o monitor {i} ({}x{})",
                        monitor.geometria.largura,
                        monitor.geometria.altura
                    )
                })
        })
        .collect()
}

/// A extensão do Clippit está viva no barramento?
pub fn extensao_presente() -> bool {
    let Ok(conexao) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    conexao
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            Some(&(NOME,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1_000,
            gio::Cancellable::NONE,
        )
        .ok()
        .and_then(|resposta| resposta.get::<(bool,)>())
        .is_some_and(|(existe,)| existe)
}

pub fn capturar(monitores: &[InfoMonitor]) -> Result<Vec<cairo::ImageSurface>> {
    let conexao = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .context("conectar ao barramento da sessão")?;
    let pasta = PastaTemp::nova()?;
    tempo::marcar("pedindo a foto à extensão");
    let resposta = conexao
        .call_sync(
            Some(NOME),
            CAMINHO,
            INTERFACE,
            "Capturar",
            Some(&(pasta.caminho().to_string_lossy().into_owned(),).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            LIMITE_MS,
            gio::Cancellable::NONE,
        )
        .context("chamar Capturar na extensão do Clippit")?;
    tempo::marcar("a extensão entregou a foto");
    let (json,) = resposta
        .get::<(String,)>()
        .ok_or_else(|| anyhow!("resposta inesperada da extensão"))?;
    let itens = ler_manifesto(&json)?;
    let ordem = casar(monitores, &itens)?;
    let imagens = ordem
        .into_iter()
        .map(|i| carregar_png(&itens[i].arquivo))
        .collect();
    tempo::marcar("PNGs lidos");
    imagens
}

#[cfg(test)]
mod testes {
    use super::*;

    fn monitor(x: f64, y: f64, l: f64, a: f64) -> InfoMonitor {
        InfoMonitor {
            geometria: Retangulo::novo(x, y, l, a),
            conector: None,
        }
    }

    const MANIFESTO: &str = r#"[
        {"x":0,"y":0,"largura":1920,"altura":1080,"escala":1,"arquivo":"/run/user/1000/c/mon0.png"},
        {"x":1920,"y":0,"largura":1280,"altura":1024,"escala":2,"arquivo":"/run/user/1000/c/mon1.png"}
    ]"#;

    #[test]
    fn le_o_manifesto_da_extensao() {
        let itens = ler_manifesto(MANIFESTO).unwrap();
        assert_eq!(itens.len(), 2);
        assert_eq!(itens[1].x, 1920.0);
        assert_eq!(itens[1].escala, 2.0);
        assert_eq!(itens[1].arquivo, PathBuf::from("/run/user/1000/c/mon1.png"));
    }

    #[test]
    fn escala_e_opcional_no_manifesto() {
        let itens =
            ler_manifesto(r#"[{"x":0,"y":0,"largura":10,"altura":10,"arquivo":"/tmp/a.png"}]"#)
                .unwrap();
        assert_eq!(itens[0].escala, 0.0);
    }

    #[test]
    fn manifesto_ruim_da_erro_claro() {
        assert!(ler_manifesto("isso nao e json")
            .unwrap_err()
            .to_string()
            .contains("ilegível"));
        assert!(ler_manifesto("[]")
            .unwrap_err()
            .to_string()
            .contains("nenhum monitor"));
        assert!(ler_manifesto(r#"[{"x":0}]"#).is_err());
    }

    #[test]
    fn casa_por_geometria_mesmo_com_a_ordem_trocada() {
        let itens = ler_manifesto(MANIFESTO).unwrap();
        let monitores = [
            monitor(1920.0, 0.0, 1280.0, 1024.0),
            monitor(0.0, 0.0, 1920.0, 1080.0),
        ];
        assert_eq!(casar(&monitores, &itens).unwrap(), vec![1, 0]);
    }

    #[test]
    fn casa_com_folga_de_um_pixel() {
        let itens = ler_manifesto(MANIFESTO).unwrap();
        let monitores = [
            monitor(0.0, 0.0, 1919.0, 1080.5),
            monitor(1921.0, 0.0, 1280.0, 1024.0),
        ];
        assert_eq!(casar(&monitores, &itens).unwrap(), vec![0, 1]);
    }

    #[test]
    fn sem_geometria_igual_usa_a_ordem_se_a_contagem_bate() {
        let itens = ler_manifesto(MANIFESTO).unwrap();
        let monitores = [
            monitor(0.0, 0.0, 1500.0, 900.0),
            monitor(1500.0, 0.0, 800.0, 600.0),
        ];
        assert_eq!(casar(&monitores, &itens).unwrap(), vec![0, 1]);
    }

    #[test]
    fn sem_geometria_igual_e_contagem_diferente_da_erro() {
        let itens = ler_manifesto(MANIFESTO).unwrap();
        let monitores = [
            monitor(0.0, 0.0, 1500.0, 900.0),
            monitor(1500.0, 0.0, 800.0, 600.0),
            monitor(2300.0, 0.0, 800.0, 600.0),
        ];
        let erro = casar(&monitores, &itens).unwrap_err();
        assert!(erro.to_string().contains("nenhuma imagem"), "{erro}");
    }
}
