//! Como a tela vira uma imagem congelada, em cada ambiente.
//!
//! Três métodos, tentados em ordem até um funcionar:
//! 1. **gnome**: a extensão do Clippit tira a captura por dentro do GNOME Shell (`com.clippit.Lancador.Capturar`),
//!    sem pedir permissão a ninguém;
//! 2. **grim**: Hyprland, Sway, niri e outros compositores wlroots;
//! 3. **portal**: `org.freedesktop.portal.Screenshot`, o caminho que todo desktop moderno entende (KDE, X11…).

pub mod arquivo;
pub mod gnome;
pub mod grim;
pub mod imagem;
pub mod portal;

use crate::geometria::{escala_do_quadro, Retangulo};
use anyhow::{anyhow, Context, Result};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metodo {
    Gnome,
    Grim,
    Portal,
}

impl Metodo {
    pub fn nome(self) -> &'static str {
        match self {
            Metodo::Gnome => "gnome",
            Metodo::Grim => "grim",
            Metodo::Portal => "portal",
        }
    }
}

impl FromStr for Metodo {
    type Err = String;

    fn from_str(texto: &str) -> Result<Self, Self::Err> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "gnome" => Ok(Metodo::Gnome),
            "grim" => Ok(Metodo::Grim),
            "portal" => Ok(Metodo::Portal),
            outro => Err(format!(
                "método desconhecido: \"{outro}\" (use gnome, grim ou portal)"
            )),
        }
    }
}

/// O que se sabe de um monitor antes de capturar.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoMonitor {
    /// Posição e tamanho em pixels lógicos, no espaço único do compositor.
    pub geometria: Retangulo,
    /// Nome da saída (`DP-1`, `eDP-1`), quando o GTK sabe.
    pub conector: Option<String>,
}

/// A imagem congelada de um monitor.
pub struct Quadro {
    /// A tela em pixels lógicos (o que os eventos do mouse usam).
    pub geometria: Retangulo,
    /// Os pixels de verdade (em tela HiDPI, mais que `geometria`).
    pub imagem: cairo::ImageSurface,
}

impl Quadro {
    /// Pixels da imagem por pixel lógico, por eixo.
    pub fn escala(&self) -> (f64, f64) {
        escala_do_quadro(
            self.imagem.width().max(0) as u32,
            self.imagem.height().max(0) as u32,
            &self.geometria,
        )
    }
}

/// O que o ambiente oferece, para escolher a ordem dos métodos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ambiente {
    /// `XDG_CURRENT_DESKTOP` em minúsculas (`zorin:gnome`, `hyprland`…).
    pub desktop: String,
    pub wayland: bool,
    /// A extensão do Clippit está no barramento (`com.clippit.Lancador`).
    pub extensao_gnome: bool,
    pub tem_grim: bool,
}

impl Ambiente {
    pub fn detectar(extensao_gnome: bool) -> Self {
        Self {
            desktop: std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .to_ascii_lowercase(),
            wayland: std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()),
            extensao_gnome,
            tem_grim: crate::saida::programa_existe("grim"),
        }
    }

    pub fn eh_gnome(&self) -> bool {
        self.desktop.contains("gnome")
    }
}

/// A ordem em que os métodos são tentados. O portal vai sempre por último: pode abrir uma janela de
/// permissão na primeira vez, então só entra quando nada mais serve.
pub fn ordem_de_metodos(ambiente: &Ambiente) -> Vec<Metodo> {
    let mut ordem = Vec::new();
    if ambiente.extensao_gnome {
        ordem.push(Metodo::Gnome);
    }
    // O mutter (GNOME) não fala o protocolo que o grim usa; nos outros compositores Wayland vale a tentativa.
    if ambiente.wayland && ambiente.tem_grim && !ambiente.eh_gnome() {
        ordem.push(Metodo::Grim);
    }
    ordem.push(Metodo::Portal);
    ordem
}

/// Tenta cada método até um dar certo. Devolve qual funcionou e os quadros, na ordem de `monitores`.
pub fn capturar(monitores: &[InfoMonitor], ordem: &[Metodo]) -> Result<(Metodo, Vec<Quadro>)> {
    if monitores.is_empty() {
        return Err(anyhow!("nenhum monitor encontrado"));
    }
    let mut falhas = Vec::new();
    for metodo in ordem {
        let resultado = match metodo {
            Metodo::Gnome => gnome::capturar(monitores),
            Metodo::Grim => grim::capturar(monitores),
            Metodo::Portal => portal::capturar(monitores),
        };
        match resultado {
            Ok(imagens) if imagens.len() != monitores.len() => falhas.push(format!(
                "{}: devolveu {} imagens para {} monitores",
                metodo.nome(),
                imagens.len(),
                monitores.len()
            )),
            Ok(imagens) => {
                let quadros = monitores
                    .iter()
                    .zip(imagens)
                    .map(|(m, imagem)| Quadro {
                        geometria: m.geometria,
                        imagem,
                    })
                    .collect();
                return Ok((*metodo, quadros));
            }
            Err(erro) => falhas.push(format!("{}: {erro:#}", metodo.nome())),
        }
    }
    Err(anyhow!(
        "não consegui capturar a tela ({})",
        falhas.join("; ")
    ))
}

/// Pasta privada (`0700`) para as imagens que passam de um programa a outro. Some quando a guarda sai de cena.
pub struct PastaTemp(PathBuf);

impl PastaTemp {
    pub fn nova() -> Result<Self> {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("clippit-captura");
        let pasta = base.join(format!("{}-{}", std::process::id(), nanos()));
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&pasta)
            .with_context(|| format!("criar {}", pasta.display()))?;
        Ok(Self(pasta))
    }

    pub fn caminho(&self) -> &Path {
        &self.0
    }

    pub fn arquivo(&self, nome: &str) -> PathBuf {
        self.0.join(nome)
    }
}

impl Drop for PastaTemp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ambiente(desktop: &str, wayland: bool, extensao: bool, grim: bool) -> Ambiente {
        Ambiente {
            desktop: desktop.into(),
            wayland,
            extensao_gnome: extensao,
            tem_grim: grim,
        }
    }

    #[test]
    fn gnome_com_extensao_usa_a_extensao_e_o_portal_de_reserva() {
        let a = ambiente("zorin:gnome", true, true, true);
        assert_eq!(ordem_de_metodos(&a), vec![Metodo::Gnome, Metodo::Portal]);
    }

    #[test]
    fn gnome_sem_extensao_vai_direto_ao_portal_mesmo_com_grim_instalado() {
        let a = ambiente("gnome", true, false, true);
        assert_eq!(ordem_de_metodos(&a), vec![Metodo::Portal]);
    }

    #[test]
    fn wlroots_usa_grim_e_o_portal_de_reserva() {
        for desktop in ["hyprland", "sway", "niri"] {
            let a = ambiente(desktop, true, false, true);
            assert_eq!(
                ordem_de_metodos(&a),
                vec![Metodo::Grim, Metodo::Portal],
                "{desktop}"
            );
        }
    }

    #[test]
    fn sem_grim_ou_sem_wayland_so_sobra_o_portal() {
        assert_eq!(
            ordem_de_metodos(&ambiente("hyprland", true, false, false)),
            vec![Metodo::Portal]
        );
        assert_eq!(
            ordem_de_metodos(&ambiente("i3", false, false, true)),
            vec![Metodo::Portal]
        );
        assert_eq!(
            ordem_de_metodos(&ambiente("kde", true, false, true)),
            vec![Metodo::Grim, Metodo::Portal],
            "KDE: o grim falha rápido e o portal assume"
        );
    }

    #[test]
    fn metodo_le_nomes_sem_ligar_para_caixa() {
        assert_eq!("GNOME".parse::<Metodo>(), Ok(Metodo::Gnome));
        assert_eq!(" grim ".parse::<Metodo>(), Ok(Metodo::Grim));
        assert!("scrot".parse::<Metodo>().is_err());
        assert_eq!(Metodo::Portal.nome(), "portal");
    }

    #[test]
    fn capturar_sem_monitor_da_erro_claro() {
        let erro = capturar(&[], &[Metodo::Portal]).err().unwrap();
        assert!(erro.to_string().contains("nenhum monitor"));
    }

    #[test]
    fn pasta_temporaria_e_privada_e_some_ao_sair() {
        let caminho;
        {
            let pasta = PastaTemp::nova().unwrap();
            caminho = pasta.caminho().to_path_buf();
            assert!(caminho.is_dir());
            use std::os::unix::fs::PermissionsExt;
            let modo = fs::metadata(&caminho).unwrap().permissions().mode() & 0o777;
            assert_eq!(modo, 0o700);
            fs::write(pasta.arquivo("x.png"), b"x").unwrap();
        }
        assert!(
            !caminho.exists(),
            "a pasta tem que sumir junto com a guarda"
        );
    }

    #[test]
    fn escala_do_quadro_vem_do_tamanho_da_imagem() {
        let imagem = cairo::ImageSurface::create(cairo::Format::ARgb32, 3840, 2160).unwrap();
        let quadro = Quadro {
            geometria: Retangulo::novo(0.0, 0.0, 1920.0, 1080.0),
            imagem,
        };
        assert_eq!(quadro.escala(), (2.0, 2.0));
    }
}
