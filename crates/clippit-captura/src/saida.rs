//! Para onde vai o resultado: área de transferência e arquivo.

use crate::captura::imagem::{jpg_bytes, png_bytes};
use anyhow::{anyhow, Context, Result};
use cairo::ImageSurface;
use chrono::NaiveDateTime;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Qualidade do JPEG salvo: boa o bastante para texto de tela sem pesar.
const QUALIDADE_JPG: u8 = 92;

/// O programa está no `PATH` e é executável?
pub fn programa_existe(nome: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|caminhos| {
        std::env::split_paths(&caminhos).any(|pasta| {
            let candidato = pasta.join(nome);
            candidato.is_file()
                && candidato
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// `Clippit 2026-12-01 14-30-05.png`
pub fn nome_do_arquivo(agora: &NaiveDateTime, extensao: &str) -> String {
    format!("Clippit {}.{extensao}", agora.format("%Y-%m-%d %H-%M-%S"))
}

/// O primeiro caminho livre em `pasta` com esse nome; se já existe (duas capturas no mesmo segundo),
/// acrescenta ` (2)`, ` (3)`… antes da extensão.
pub fn caminho_livre(pasta: &Path, nome: &str) -> PathBuf {
    let candidato = pasta.join(nome);
    if !candidato.exists() {
        return candidato;
    }
    let (base, extensao) = match nome.rsplit_once('.') {
        Some((base, ext)) => (base, format!(".{ext}")),
        None => (nome, String::new()),
    };
    (2u32..)
        .map(|n| pasta.join(format!("{base} ({n}){extensao}")))
        .find(|p| !p.exists())
        .unwrap_or(candidato)
}

/// Os bytes do arquivo no formato pedido (`png` ou `jpg`).
pub fn codificar(superficie: &ImageSurface, formato: &str) -> Result<Vec<u8>> {
    match formato {
        "jpg" | "jpeg" => jpg_bytes(superficie, QUALIDADE_JPG),
        _ => png_bytes(superficie),
    }
}

/// Grava na pasta de capturas com o nome por data e hora. Devolve o caminho gravado.
pub fn salvar(
    superficie: &ImageSurface,
    pasta: &Path,
    formato: &str,
    agora: &NaiveDateTime,
) -> Result<PathBuf> {
    std::fs::create_dir_all(pasta).with_context(|| format!("criar a pasta {}", pasta.display()))?;
    let extensao = if formato == "jpg" { "jpg" } else { "png" };
    let caminho = caminho_livre(pasta, &nome_do_arquivo(agora, extensao));
    std::fs::write(&caminho, codificar(superficie, extensao)?)
        .with_context(|| format!("gravar {}", caminho.display()))?;
    Ok(caminho)
}

/// Grava num caminho escolhido; o formato vem da extensão (`.jpg`/`.jpeg` é JPEG, o resto é PNG).
pub fn salvar_em(superficie: &ImageSurface, caminho: &Path) -> Result<()> {
    let formato = match caminho
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "jpg",
        _ => "png",
    };
    if let Some(pai) = caminho.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(pai).with_context(|| format!("criar a pasta {}", pai.display()))?;
    }
    std::fs::write(caminho, codificar(superficie, formato)?)
        .with_context(|| format!("gravar {}", caminho.display()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copia {
    /// `wl-copy` fica servindo a imagem em segundo plano depois que a captura fecha.
    WlCopy,
    /// Área de transferência do GTK; a captura continua viva (escondida) até outro programa copiar.
    Gtk,
}

/// Qual caminho usar para copiar a imagem. O `wl-copy` é o certo nos compositores wlroots, mas no GNOME
/// ele depende de um foco que o Shell nem sempre dá; ali o GTK cuida.
pub fn escolher_copia(desktop: &str, wayland: bool, tem_wl_copy: bool) -> Copia {
    if wayland && tem_wl_copy && !desktop.to_ascii_lowercase().contains("gnome") {
        Copia::WlCopy
    } else {
        Copia::Gtk
    }
}

/// [`escolher_copia`] com o que o ambiente de verdade diz.
pub fn copia_do_ambiente() -> Copia {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    escolher_copia(&desktop, wayland, programa_existe("wl-copy"))
}

/// O tipo MIME da imagem copiada.
pub const TIPO_PNG: &str = "image/png";
/// O tipo MIME do texto copiado (a leitura do texto da imagem e a resposta da IA).
pub const TIPO_TEXTO: &str = "text/plain;charset=utf-8";

/// Entrega `dados` ao `wl-copy`, que os mantém na área de transferência com o tipo MIME dado (`TIPO_PNG`
/// ou `TIPO_TEXTO`).
pub fn copiar_com_wl_copy(dados: &[u8], tipo: &str) -> Result<()> {
    copiar_com_programa(Path::new("wl-copy"), &[], dados, tipo)
}

/// [`copiar_com_wl_copy`] com o programa (e os argumentos que vão antes dos dele) à escolha: os testes
/// usam um `sh` com um roteiro no lugar do `wl-copy`.
fn copiar_com_programa(
    programa: &Path,
    prefixo: &[&OsStr],
    dados: &[u8],
    tipo: &str,
) -> Result<()> {
    let mut filho = Command::new(programa)
        .args(prefixo)
        .args(["--type", tipo])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("executar o {}", programa.display()))?;
    let mut entrada = filho
        .stdin
        .take()
        .ok_or_else(|| anyhow!("o wl-copy não abriu a entrada"))?;
    entrada
        .write_all(dados)
        .context("enviar os dados ao wl-copy")?;
    drop(entrada);
    let status = filho.wait().context("esperar o wl-copy")?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow!("o wl-copy terminou com {status}"))
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::captura::imagem::superficie_lisa;
    use chrono::NaiveDate;

    fn momento() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 1)
            .unwrap()
            .and_hms_opt(14, 30, 5)
            .unwrap()
    }

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("clippit-saida-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn nome_do_arquivo_leva_data_e_hora_sem_dois_pontos() {
        assert_eq!(
            nome_do_arquivo(&momento(), "png"),
            "Clippit 2026-12-01 14-30-05.png"
        );
    }

    #[test]
    fn caminho_livre_acrescenta_numero_antes_da_extensao() {
        let pasta = pasta_de_teste("livre");
        std::fs::create_dir_all(&pasta).unwrap();
        let nome = "Clippit 2026-12-01 14-30-05.png";
        assert_eq!(caminho_livre(&pasta, nome), pasta.join(nome));
        std::fs::write(pasta.join(nome), b"x").unwrap();
        assert_eq!(
            caminho_livre(&pasta, nome),
            pasta.join("Clippit 2026-12-01 14-30-05 (2).png")
        );
        std::fs::write(pasta.join("Clippit 2026-12-01 14-30-05 (2).png"), b"x").unwrap();
        assert_eq!(
            caminho_livre(&pasta, nome),
            pasta.join("Clippit 2026-12-01 14-30-05 (3).png")
        );
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn salvar_cria_a_pasta_e_nao_sobrescreve() {
        let pasta = pasta_de_teste("salvar").join("fundo/da/pasta");
        let imagem = superficie_lisa(20, 10, (9, 9, 9));
        let a = salvar(&imagem, &pasta, "png", &momento()).unwrap();
        let b = salvar(&imagem, &pasta, "png", &momento()).unwrap();
        assert_ne!(a, b, "a segunda captura no mesmo segundo ganha outro nome");
        assert!(a.is_file() && b.is_file());
        assert_eq!(&std::fs::read(&a).unwrap()[..4], b"\x89PNG");
        let _ = std::fs::remove_dir_all(pasta_de_teste("salvar"));
    }

    #[test]
    fn salvar_em_jpg_grava_jpeg_e_formato_estranho_vira_png() {
        let pasta = pasta_de_teste("formato");
        let imagem = superficie_lisa(20, 10, (200, 100, 50));
        let jpg = salvar(&imagem, &pasta, "jpg", &momento()).unwrap();
        assert_eq!(jpg.extension().unwrap(), "jpg");
        assert_eq!(&std::fs::read(&jpg).unwrap()[..2], &[0xff, 0xd8]);
        let estranho = salvar(&imagem, &pasta, "webp", &momento()).unwrap();
        assert_eq!(estranho.extension().unwrap(), "png");
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn salvar_em_escolhe_o_formato_pela_extensao() {
        let pasta = pasta_de_teste("em");
        let imagem = superficie_lisa(8, 8, (1, 2, 3));
        salvar_em(&imagem, &pasta.join("a/b.JPEG")).unwrap();
        salvar_em(&imagem, &pasta.join("c.png")).unwrap();
        salvar_em(&imagem, &pasta.join("d")).unwrap();
        assert_eq!(
            &std::fs::read(pasta.join("a/b.JPEG")).unwrap()[..2],
            &[0xff, 0xd8]
        );
        assert_eq!(
            &std::fs::read(pasta.join("c.png")).unwrap()[..4],
            b"\x89PNG"
        );
        assert_eq!(&std::fs::read(pasta.join("d")).unwrap()[..4], b"\x89PNG");
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn copia_por_wl_copy_so_fora_do_gnome_e_com_o_programa_instalado() {
        assert_eq!(escolher_copia("hyprland", true, true), Copia::WlCopy);
        assert_eq!(escolher_copia("sway", true, true), Copia::WlCopy);
        assert_eq!(escolher_copia("zorin:GNOME", true, true), Copia::Gtk);
        assert_eq!(escolher_copia("hyprland", true, false), Copia::Gtk);
        assert_eq!(escolher_copia("i3", false, true), Copia::Gtk);
    }

    /// Um roteiro no lugar do `wl-copy`: guarda o que recebeu ao lado dele e sai com o código pedido.
    fn roteiro_que_grava(pasta: &Path, codigo: i32) -> PathBuf {
        let arquivo = pasta.join("wl-copy.sh");
        std::fs::write(
            &arquivo,
            format!(
                "dir=$(dirname \"$0\")\nprintf '%s|%s' \"$1\" \"$2\" > \"$dir/args\"\ncat > \"$dir/dados\"\nexit {codigo}\n"
            ),
        )
        .unwrap();
        arquivo
    }

    #[test]
    fn wl_copy_recebe_o_tipo_e_os_bytes_sem_mexer_em_nada() {
        let pasta = pasta_de_teste("wlcopy");
        std::fs::create_dir_all(&pasta).unwrap();
        let roteiro = roteiro_que_grava(&pasta, 0);
        // Com NUL e bytes que não são UTF-8, como num PNG.
        let png = [0x89, b'P', b'N', b'G', 0, 0xff, 0xfe, b'\n', 0, 1];
        copiar_com_programa(Path::new("/bin/sh"), &[roteiro.as_os_str()], &png, TIPO_PNG).unwrap();
        assert_eq!(
            std::fs::read_to_string(pasta.join("args")).unwrap(),
            "--type|image/png"
        );
        assert_eq!(std::fs::read(pasta.join("dados")).unwrap(), png);

        copiar_com_programa(
            Path::new("/bin/sh"),
            &[roteiro.as_os_str()],
            "olá, mundo\ncom acento".as_bytes(),
            TIPO_TEXTO,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(pasta.join("args")).unwrap(),
            "--type|text/plain;charset=utf-8"
        );
        assert_eq!(
            std::fs::read_to_string(pasta.join("dados")).unwrap(),
            "olá, mundo\ncom acento"
        );
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn wl_copy_que_falha_vira_erro_e_programa_ausente_tambem() {
        let pasta = pasta_de_teste("wlcopy-erro");
        std::fs::create_dir_all(&pasta).unwrap();
        let roteiro = roteiro_que_grava(&pasta, 3);
        let erro = copiar_com_programa(
            Path::new("/bin/sh"),
            &[roteiro.as_os_str()],
            b"x",
            TIPO_TEXTO,
        )
        .unwrap_err();
        assert!(format!("{erro:#}").contains("terminou com"), "{erro:#}");
        let ausente = copiar_com_programa(Path::new("/não/existe/wl-copy"), &[], b"x", TIPO_TEXTO)
            .unwrap_err();
        assert!(format!("{ausente:#}").contains("executar o"), "{ausente:#}");
        let _ = std::fs::remove_dir_all(pasta);
    }

    #[test]
    fn programa_existe_olha_o_path() {
        assert!(programa_existe("sh"));
        assert!(!programa_existe("programa-que-nao-existe-clippit"));
    }
}
