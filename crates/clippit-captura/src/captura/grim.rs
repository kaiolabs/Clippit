//! Captura com o `grim`, para Hyprland, Sway, niri e os demais compositores que falam wlr-screencopy.

use super::imagem::carregar_png;
use super::{InfoMonitor, PastaTemp};
use anyhow::{anyhow, Context, Result};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Mais que isso é o compositor sem suporte ou travado; o próximo método assume.
const LIMITE: Duration = Duration::from_secs(10);

/// Os argumentos do grim para um monitor: pela saída quando se sabe o nome, senão pela geometria.
pub fn argumentos(monitor: &InfoMonitor, arquivo: &Path) -> Vec<String> {
    let mut args = Vec::new();
    match monitor.conector.as_deref() {
        Some(nome) if !nome.is_empty() => {
            args.push("-o".to_string());
            args.push(nome.to_string());
        }
        _ => {
            let g = monitor.geometria;
            args.push("-g".to_string());
            args.push(format!(
                "{},{} {}x{}",
                g.x.round() as i64,
                g.y.round() as i64,
                g.largura.round() as i64,
                g.altura.round() as i64
            ));
        }
    }
    args.push("-t".to_string());
    args.push("png".to_string());
    args.push(arquivo.to_string_lossy().into_owned());
    args
}

/// Espera o processo terminar; passou do limite, mata.
fn esperar(mut filho: Child, limite: Duration) -> Result<()> {
    let inicio = Instant::now();
    loop {
        match filho.try_wait().context("esperar o grim")? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                let mut texto = String::new();
                if let Some(mut erro) = filho.stderr.take() {
                    let _ = erro.read_to_string(&mut texto);
                }
                return Err(anyhow!("o grim terminou com {status}: {}", texto.trim()));
            }
            None if inicio.elapsed() > limite => {
                let _ = filho.kill();
                let _ = filho.wait();
                return Err(anyhow!("o grim demorou mais de {} s", limite.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

pub fn capturar(monitores: &[InfoMonitor]) -> Result<Vec<cairo::ImageSurface>> {
    let pasta = PastaTemp::nova()?;
    // Um grim por monitor, todos ao mesmo tempo: a tela inteira congela no mesmo instante.
    let mut filhos = Vec::new();
    for (i, monitor) in monitores.iter().enumerate() {
        let arquivo = pasta.arquivo(&format!("mon{i}.png"));
        let filho = Command::new("grim")
            .args(argumentos(monitor, &arquivo))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("executar o grim")?;
        filhos.push((filho, arquivo));
    }
    let mut imagens = Vec::new();
    for (filho, arquivo) in filhos {
        esperar(filho, LIMITE)?;
        imagens.push(carregar_png(&arquivo)?);
    }
    Ok(imagens)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::geometria::Retangulo;
    use std::path::PathBuf;

    fn monitor(conector: Option<&str>) -> InfoMonitor {
        InfoMonitor {
            geometria: Retangulo::novo(1920.0, 0.0, 1280.0, 1024.0),
            conector: conector.map(String::from),
        }
    }

    #[test]
    fn usa_o_nome_da_saida_quando_existe() {
        let args = argumentos(&monitor(Some("DP-1")), &PathBuf::from("/tmp/a.png"));
        assert_eq!(args, ["-o", "DP-1", "-t", "png", "/tmp/a.png"]);
    }

    #[test]
    fn sem_nome_da_saida_usa_a_geometria() {
        let args = argumentos(&monitor(None), &PathBuf::from("/tmp/a.png"));
        assert_eq!(args, ["-g", "1920,0 1280x1024", "-t", "png", "/tmp/a.png"]);
        let vazio = argumentos(&monitor(Some("")), &PathBuf::from("/tmp/a.png"));
        assert_eq!(vazio[0], "-g", "nome vazio não serve");
    }

    fn filho(programa: &str, args: &[&str]) -> Child {
        Command::new(programa)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    #[test]
    fn esperar_aceita_saida_zero() {
        assert!(esperar(filho("true", &[]), Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn esperar_reclama_de_saida_diferente_de_zero() {
        let erro = esperar(
            filho("sh", &["-c", "echo sem suporte >&2; exit 3"]),
            Duration::from_secs(5),
        )
        .unwrap_err();
        let texto = erro.to_string();
        assert!(texto.contains("sem suporte"), "{texto}");
    }

    #[test]
    fn esperar_mata_o_que_passa_do_limite() {
        let inicio = Instant::now();
        let erro = esperar(filho("sleep", &["30"]), Duration::from_millis(120)).unwrap_err();
        assert!(erro.to_string().contains("demorou"), "{erro}");
        assert!(inicio.elapsed() < Duration::from_secs(5));
    }
}
