//! Imagens que já existem no lugar da tela (`--imagem`): para testar sem compositor e para anotar um arquivo.

use super::imagem::carregar_imagem;
use super::Quadro;
use crate::geometria::Retangulo;
use anyhow::Result;
use std::path::PathBuf;

/// Um quadro por arquivo. `escala` diz quantos pixels da imagem valem 1 px lógico (2 simula uma tela HiDPI).
pub fn quadros_de_arquivos(caminhos: &[PathBuf], escala: f64) -> Result<Vec<Quadro>> {
    caminhos
        .iter()
        .map(|caminho| {
            let imagem = carregar_imagem(caminho)?;
            let geometria = Retangulo::novo(
                0.0,
                0.0,
                f64::from(imagem.width()) / escala,
                f64::from(imagem.height()) / escala,
            );
            Ok(Quadro { geometria, imagem })
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::captura::imagem::{png_bytes, superficie_lisa};

    #[test]
    fn a_escala_encolhe_a_geometria_logica_e_nao_a_imagem() {
        let pasta =
            std::env::temp_dir().join(format!("clippit-captura-arq-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let arquivo = pasta.join("a.png");
        std::fs::write(
            &arquivo,
            png_bytes(&superficie_lisa(400, 200, (1, 2, 3))).unwrap(),
        )
        .unwrap();

        let quadros = quadros_de_arquivos(std::slice::from_ref(&arquivo), 2.0).unwrap();
        assert_eq!(quadros.len(), 1);
        assert_eq!(
            quadros[0].geometria,
            Retangulo::novo(0.0, 0.0, 200.0, 100.0)
        );
        assert_eq!(quadros[0].imagem.width(), 400);
        assert_eq!(quadros[0].escala(), (2.0, 2.0));

        assert!(quadros_de_arquivos(&[pasta.join("nao-existe.png")], 1.0).is_err());
        let _ = std::fs::remove_dir_all(pasta);
    }
}
