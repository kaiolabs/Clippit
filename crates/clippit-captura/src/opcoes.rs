//! Argumentos da linha de comando. O uso normal é sem argumento nenhum (a extensão, o Quickshell e o atalho
//! de quem usa niri/KDE/X11 só chamam `clippit-captura`); o resto serve para testar e para abrir uma imagem
//! que já existe.

use crate::captura::Metodo;
use crate::geometria::Retangulo;
use std::path::PathBuf;

pub const AJUDA: &str = "\
clippit-captura — captura de tela do Clippit

Uso: clippit-captura [opções]

Sem opções: congela a tela, deixa arrastar uma área, anotar, copiar ou salvar.
Chamar de novo com a captura aberta fecha a captura.

Opções:
  --imagem ARQ[,ARQ...]   usa estas imagens no lugar da tela (abre em janela comum)
  --escala N              com --imagem: quantos pixels da imagem valem 1 px lógico (padrão 1)
  --metodo NOME           força como capturar: gnome, grim ou portal
  --anotacoes ARQ.json    desenha por cima da imagem as anotações deste arquivo (testes e QA)
  --selecao X,Y,L,A       já começa com esta área selecionada (pixels lógicos)
  --saida ARQ             com --selecao: salva a área em ARQ e sai, sem esperar ninguém
  --fechar-em MS          fecha sozinho depois de MS milissegundos
  -V, --versao            mostra a versão
  -h, --ajuda             mostra esta ajuda
";

#[derive(Debug, Default, PartialEq)]
pub struct Opcoes {
    pub imagens: Vec<PathBuf>,
    pub escala: Option<f64>,
    pub metodo: Option<Metodo>,
    pub anotacoes: Option<PathBuf>,
    pub selecao: Option<Retangulo>,
    pub saida: Option<PathBuf>,
    pub fechar_em_ms: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Comando {
    Executar(Opcoes),
    Ajuda,
    Versao,
}

fn valor(args: &mut impl Iterator<Item = String>, nome: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{nome} precisa de um valor"))
}

fn numeros(texto: &str, quantos: usize, nome: &str) -> Result<Vec<f64>, String> {
    let partes: Vec<&str> = texto.split(',').map(str::trim).collect();
    if partes.len() != quantos {
        return Err(format!(
            "{nome} espera {quantos} números separados por vírgula"
        ));
    }
    partes
        .iter()
        .map(|p| {
            p.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{nome}: \"{p}\" não é um número"))
        })
        .collect()
}

/// Lê os argumentos (sem o nome do programa).
pub fn analisar<I: IntoIterator<Item = String>>(args: I) -> Result<Comando, String> {
    let mut args = args.into_iter();
    let mut opcoes = Opcoes::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--ajuda" | "--help" => return Ok(Comando::Ajuda),
            "-V" | "--versao" | "--version" => return Ok(Comando::Versao),
            "--imagem" => {
                let lista = valor(&mut args, "--imagem")?;
                opcoes.imagens.extend(
                    lista
                        .split(',')
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                        .map(PathBuf::from),
                );
                if opcoes.imagens.is_empty() {
                    return Err("--imagem precisa de pelo menos um arquivo".into());
                }
            }
            "--escala" => {
                let n = numeros(&valor(&mut args, "--escala")?, 1, "--escala")?[0];
                if n <= 0.0 {
                    return Err("--escala precisa ser maior que zero".into());
                }
                opcoes.escala = Some(n);
            }
            "--metodo" => {
                let nome = valor(&mut args, "--metodo")?;
                opcoes.metodo = Some(nome.parse::<Metodo>()?);
            }
            "--anotacoes" => {
                opcoes.anotacoes = Some(PathBuf::from(valor(&mut args, "--anotacoes")?))
            }
            "--selecao" => {
                let n = numeros(&valor(&mut args, "--selecao")?, 4, "--selecao")?;
                if n[2] <= 0.0 || n[3] <= 0.0 {
                    return Err("--selecao precisa de largura e altura maiores que zero".into());
                }
                opcoes.selecao = Some(Retangulo::novo(n[0], n[1], n[2], n[3]));
            }
            "--saida" => opcoes.saida = Some(PathBuf::from(valor(&mut args, "--saida")?)),
            "--fechar-em" => {
                let texto = valor(&mut args, "--fechar-em")?;
                let ms = texto.trim().parse::<u64>().map_err(|_| {
                    format!("--fechar-em: \"{texto}\" não é um número de milissegundos")
                })?;
                opcoes.fechar_em_ms = Some(ms);
            }
            outra => return Err(format!("opção desconhecida: {outra}")),
        }
    }
    if opcoes.saida.is_some() && opcoes.selecao.is_none() {
        return Err("--saida só faz sentido com --selecao".into());
    }
    if opcoes.escala.is_some() && opcoes.imagens.is_empty() {
        return Err("--escala só vale junto com --imagem".into());
    }
    Ok(Comando::Executar(opcoes))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ler(args: &[&str]) -> Result<Comando, String> {
        analisar(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn sem_argumentos_e_o_uso_normal() {
        assert_eq!(ler(&[]), Ok(Comando::Executar(Opcoes::default())));
    }

    #[test]
    fn ajuda_e_versao_ganham_de_tudo() {
        assert_eq!(ler(&["--ajuda"]), Ok(Comando::Ajuda));
        assert_eq!(ler(&["-h"]), Ok(Comando::Ajuda));
        assert_eq!(ler(&["--imagem", "a.png", "-V"]), Ok(Comando::Versao));
    }

    #[test]
    fn imagens_aceitam_lista_separada_por_virgula() {
        let Ok(Comando::Executar(o)) = ler(&["--imagem", "a.png, b.png", "--escala", "2"]) else {
            panic!("deveria entender");
        };
        assert_eq!(
            o.imagens,
            vec![PathBuf::from("a.png"), PathBuf::from("b.png")]
        );
        assert_eq!(o.escala, Some(2.0));
    }

    #[test]
    fn selecao_e_saida_andam_juntas() {
        let Ok(Comando::Executar(o)) = ler(&[
            "--imagem",
            "a.png",
            "--selecao",
            "10,20,300.5,40",
            "--saida",
            "/tmp/x.png",
        ]) else {
            panic!("deveria entender");
        };
        assert_eq!(o.selecao, Some(Retangulo::novo(10.0, 20.0, 300.5, 40.0)));
        assert_eq!(o.saida, Some(PathBuf::from("/tmp/x.png")));
        assert!(ler(&["--saida", "/tmp/x.png"]).is_err());
    }

    #[test]
    fn metodo_so_aceita_os_conhecidos() {
        let Ok(Comando::Executar(o)) = ler(&["--metodo", "grim"]) else {
            panic!("deveria entender");
        };
        assert_eq!(o.metodo, Some(Metodo::Grim));
        assert!(ler(&["--metodo", "xyz"]).is_err());
    }

    #[test]
    fn valores_ruins_dao_erro_claro() {
        assert!(ler(&["--imagem"])
            .unwrap_err()
            .contains("precisa de um valor"));
        assert!(ler(&["--selecao", "1,2,3"])
            .unwrap_err()
            .contains("4 números"));
        assert!(ler(&["--selecao", "1,2,0,3"])
            .unwrap_err()
            .contains("maiores que zero"));
        assert!(ler(&["--selecao", "a,b,c,d"])
            .unwrap_err()
            .contains("não é um número"));
        assert!(ler(&["--escala", "0", "--imagem", "a.png"]).is_err());
        assert!(ler(&["--escala", "2"]).unwrap_err().contains("--imagem"));
        assert!(ler(&["--fechar-em", "logo"]).is_err());
        assert!(ler(&["--nada"]).unwrap_err().contains("desconhecida"));
        assert!(ler(&["--selecao", "NaN,0,10,10"]).is_err());
    }

    #[test]
    fn fechar_em_le_milissegundos() {
        let Ok(Comando::Executar(o)) = ler(&["--fechar-em", "1500"]) else {
            panic!("deveria entender");
        };
        assert_eq!(o.fechar_em_ms, Some(1500));
    }

    #[test]
    fn anotacoes_vem_de_um_arquivo() {
        let Ok(Comando::Executar(o)) = ler(&["--imagem", "a.png", "--anotacoes", "x.json"]) else {
            panic!("deveria entender");
        };
        assert_eq!(o.anotacoes, Some(PathBuf::from("x.json")));
        assert!(ler(&["--anotacoes"])
            .unwrap_err()
            .contains("precisa de um valor"));
    }
}
