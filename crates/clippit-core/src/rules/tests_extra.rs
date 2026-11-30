#[cfg(test)]
mod extra {
    use super::super::io::{carregar_de_string, gravar_arquivo, ler_arquivo};
    use super::super::model::{
        ArquivoRegras, FazerToml, QuandoToml, RegraToml, MAX_REGEX_CHARS, MAX_REGRAS,
    };
    use super::super::MotorRegras;
    use crate::privacy::criar_pasta_privada;
    use std::fs;

    #[test]
    fn limite_101_regras() {
        let mut regras = Vec::new();
        for i in 0..=MAX_REGRAS {
            regras.push(RegraToml {
                nome: format!("r{i}"),
                ativa: true,
                reescrever: false,
                quando: QuandoToml::default(),
                fazer: vec![FazerToml::Nome("aparar".into())],
                de: String::new(),
                para: String::new(),
            });
        }
        let (motor, avisos) = MotorRegras::from_arquivo(ArquivoRegras { regra: regras });
        assert!(!avisos.is_empty());
        assert_eq!(motor.regras().len(), MAX_REGRAS);
    }

    #[test]
    fn regex_longa_ignorada() {
        let pat = "a".repeat(MAX_REGEX_CHARS + 1);
        let (_motor, avisos) = MotorRegras::from_arquivo(ArquivoRegras {
            regra: vec![RegraToml {
                nome: "x".into(),
                ativa: true,
                reescrever: false,
                quando: QuandoToml {
                    regex: pat,
                    ..Default::default()
                },
                fazer: vec![FazerToml::Nome("aparar".into())],
                de: String::new(),
                para: String::new(),
            }],
        });
        assert!(!avisos.is_empty());
    }

    #[test]
    fn round_trip_toml() {
        let path = std::env::temp_dir().join(format!("clippit-regras-rt-{}", std::process::id()));
        let arq = ArquivoRegras {
            regra: vec![RegraToml {
                nome: "Limpar".into(),
                ativa: true,
                reescrever: false,
                quando: QuandoToml {
                    tipo: "url".into(),
                    ..Default::default()
                },
                fazer: vec![FazerToml::Nome("limpar_url".into())],
                de: String::new(),
                para: String::new(),
            }],
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, toml::to_string_pretty(&arq).unwrap()).unwrap();
        let lido = ler_arquivo(&path).unwrap();
        assert_eq!(lido, arq);
        let raw = std::fs::read_to_string(&path).unwrap();
        let (motor, _) = carregar_de_string(&raw);
        assert_eq!(motor.regras().len(), 1);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn arquivo_ausente_motor_vazio() {
        let path =
            std::env::temp_dir().join(format!("clippit-regras-ausente-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let (motor, avisos) = super::super::io::carregar_arquivo(&path);
        assert!(motor.regras().is_empty());
        assert!(avisos.is_empty());
    }

    #[test]
    fn arquivo_corrompido() {
        let (motor, avisos) = carregar_de_string("[[[nao");
        assert!(motor.regras().is_empty());
        assert!(!avisos.is_empty());
    }

    #[test]
    fn gravar_atomico_e_permissoes() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let raiz = std::env::temp_dir().join(format!("clippit-regras-io-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raiz);
        let dir = raiz.join("clippit");
        criar_pasta_privada(&dir).unwrap();
        let path = dir.join("regras.toml");
        let arq = ArquivoRegras::default();
        gravar_arquivo(&path, &arq).unwrap();
        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(!path.with_extension("toml.tmp").exists());
        let _ = fs::remove_dir_all(&raiz);
    }
}
