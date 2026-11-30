use super::compile::{compilar, AcaoCompilada, QuandoCompilado, RegraCompilada};
use super::model::{ArquivoRegras, TipoConteudo, MAX_TEXTO_BYTES};
use super::tipo::classificar_tipo;
use super::url::limpar_url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaCopia<'a> {
    pub texto: &'a str,
    pub app_id: &'a str,
    pub wm_class: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoAplicacao {
    pub ignorar: bool,
    pub texto_final: String,
    pub fixar: bool,
    pub reescrever: bool,
    pub regras_aplicadas: Vec<String>,
}

#[derive(Clone, Default)]
pub struct MotorRegras {
    regras: Vec<RegraCompilada>,
}

impl MotorRegras {
    pub fn vazio() -> Self {
        Self { regras: vec![] }
    }

    pub fn from_arquivo(arq: ArquivoRegras) -> (Self, Vec<String>) {
        let (regras, avisos) = compilar(arq);
        (Self { regras }, avisos)
    }

    pub fn regras(&self) -> &[RegraCompilada] {
        &self.regras
    }
}

pub fn aplicar(motor: &MotorRegras, entrada: EntradaCopia<'_>) -> ResultadoAplicacao {
    let mut texto = entrada.texto.to_string();
    if texto.len() > MAX_TEXTO_BYTES {
        return ResultadoAplicacao {
            ignorar: false,
            texto_final: texto,
            fixar: false,
            reescrever: false,
            regras_aplicadas: vec![],
        };
    }
    let mut ignorar = false;
    let mut fixar = false;
    let mut reescrever = false;
    let mut nomes = Vec::new();
    let tipo = classificar_tipo(&texto);

    'regras: for regra in &motor.regras {
        if !caso_quando(&regra.quando, &entrada, &texto, tipo) {
            continue;
        }
        nomes.push(regra.nome.clone());
        if regra.reescrever {
            reescrever = true;
        }
        for acao in &regra.acoes {
            match acao {
                AcaoCompilada::Ignorar => {
                    ignorar = true;
                    break 'regras;
                }
                AcaoCompilada::LimparUrl => {
                    texto = limpar_url(&texto);
                }
                AcaoCompilada::Aparar => {
                    texto = aparar(&texto);
                }
                AcaoCompilada::Substituir { regex, para } => {
                    texto = regex.replace_all(&texto, para.as_str()).into_owned();
                }
                AcaoCompilada::Fixar => {
                    fixar = true;
                }
            }
        }
    }

    ResultadoAplicacao {
        ignorar,
        texto_final: texto,
        fixar,
        reescrever,
        regras_aplicadas: nomes,
    }
}

fn caso_quando(
    q: &QuandoCompilado,
    entrada: &EntradaCopia<'_>,
    texto: &str,
    tipo: TipoConteudo,
) -> bool {
    if !q.app.is_empty() && !app_casa(&q.app, entrada.app_id, entrada.wm_class) {
        return false;
    }
    if !q.tipo.is_empty() {
        let Some(esperado) = TipoConteudo::parse(&q.tipo) else {
            return false;
        };
        if tipo != esperado {
            return false;
        }
    }
    if !q.contem.is_empty() && !texto.contains(&q.contem) {
        return false;
    }
    if let Some(rx) = &q.regex {
        if !rx.is_match(texto) {
            return false;
        }
    }
    true
}

fn app_casa(filtro: &str, app_id: &str, wm_class: &str) -> bool {
    let f = filtro.to_ascii_lowercase();
    let a = app_id.to_ascii_lowercase();
    let w = wm_class.to_ascii_lowercase();
    a.contains(&f) || w.contains(&f)
}

fn aparar(s: &str) -> String {
    s.trim_matches(|c: char| c.is_whitespace()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::model::{ArquivoRegras, FazerToml, QuandoToml, RegraToml};

    fn regra_simples(nome: &str, quando: QuandoToml, fazer: Vec<&str>) -> RegraToml {
        RegraToml {
            nome: nome.into(),
            ativa: true,
            reescrever: false,
            quando,
            fazer: fazer
                .into_iter()
                .map(|s| FazerToml::Nome(s.into()))
                .collect(),
            de: String::new(),
            para: String::new(),
        }
    }

    fn motor_com(regras: Vec<RegraToml>) -> MotorRegras {
        MotorRegras::from_arquivo(ArquivoRegras { regra: regras }).0
    }

    #[test]
    fn ignorar_encerra() {
        let m = motor_com(vec![
            regra_simples("i", QuandoToml::default(), vec!["ignorar"]),
            regra_simples("s", QuandoToml::default(), vec!["aparar"]),
        ]);
        let r = aplicar(
            &m,
            EntradaCopia {
                texto: "  x  ",
                app_id: "",
                wm_class: "",
            },
        );
        assert!(r.ignorar);
        assert_eq!(r.texto_final, "  x  ");
        assert_eq!(r.regras_aplicadas, vec!["i"]);
    }

    #[test]
    fn ordem_acoes_e_e_logico() {
        let m = motor_com(vec![RegraToml {
            nome: "sub".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml {
                contem: "utm".into(),
                ..Default::default()
            },
            fazer: vec![
                FazerToml::Nome("limpar_url".into()),
                FazerToml::Nome("aparar".into()),
            ],
            de: String::new(),
            para: String::new(),
        }]);
        let url = " https://a.com/?id=1&utm_source=z ";
        let r = aplicar(
            &m,
            EntradaCopia {
                texto: url,
                app_id: "",
                wm_class: "",
            },
        );
        assert_eq!(r.texto_final, "https://a.com/?id=1");
    }

    #[test]
    fn substituir_captura() {
        let m = motor_com(vec![RegraToml {
            nome: "r".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![FazerToml::Nome("substituir".into())],
            de: "(foo)(bar)".into(),
            para: "$1-$2".into(),
        }]);
        let r = aplicar(
            &m,
            EntradaCopia {
                texto: "foobar",
                app_id: "",
                wm_class: "",
            },
        );
        assert_eq!(r.texto_final, "foo-bar");
    }

    #[test]
    fn app_substring_casefold() {
        let m = motor_com(vec![regra_simples(
            "f",
            QuandoToml {
                app: "FireFox".into(),
                ..Default::default()
            },
            vec!["aparar"],
        )]);
        let r = aplicar(
            &m,
            EntradaCopia {
                texto: "  a ",
                app_id: "org.mozilla.firefox",
                wm_class: "",
            },
        );
        assert_eq!(r.texto_final, "a");
        let r2 = aplicar(
            &m,
            EntradaCopia {
                texto: "  a ",
                app_id: "other",
                wm_class: "firefox",
            },
        );
        assert_eq!(r2.texto_final, "a");
    }

    #[test]
    fn tipo_url_conservador() {
        let m = motor_com(vec![regra_simples(
            "u",
            QuandoToml {
                tipo: "url".into(),
                ..Default::default()
            },
            vec!["aparar"],
        )]);
        let ok = aplicar(
            &m,
            EntradaCopia {
                texto: " https://ex.com ",
                app_id: "",
                wm_class: "",
            },
        );
        assert_eq!(ok.regras_aplicadas, vec!["u"]);
        let noop = aplicar(
            &m,
            EntradaCopia {
                texto: "sem scheme",
                app_id: "",
                wm_class: "",
            },
        );
        assert!(noop.regras_aplicadas.is_empty());
    }

    #[test]
    fn regex_invalida_ignorada_no_compilar() {
        let (_m, avisos) = MotorRegras::from_arquivo(ArquivoRegras {
            regra: vec![RegraToml {
                nome: "bad".into(),
                ativa: true,
                reescrever: false,
                quando: QuandoToml {
                    regex: "[(".into(),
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
    fn texto_2mb_nao_aplica() {
        let m = motor_com(vec![regra_simples(
            "a",
            QuandoToml::default(),
            vec!["aparar"],
        )]);
        let big = "x".repeat(2 * 1024 * 1024);
        let r = aplicar(
            &m,
            EntradaCopia {
                texto: &big,
                app_id: "",
                wm_class: "",
            },
        );
        assert_eq!(r.texto_final.len(), big.len());
        assert!(r.regras_aplicadas.is_empty());
    }

    #[test]
    fn regex_patologica_limite() {
        use super::super::compile::compilar_regex;
        use std::time::{Duration, Instant};
        let pat = "(a+)+b";
        let rx = compilar_regex(pat).unwrap();
        let evil = "a".repeat(28);
        let start = Instant::now();
        let _ = rx.is_match(&evil);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
