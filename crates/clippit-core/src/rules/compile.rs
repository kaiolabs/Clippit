use super::model::{ArquivoRegras, FazerToml, QuandoToml, RegraToml, MAX_REGEX_CHARS, MAX_REGRAS};
use regex::{Regex, RegexBuilder};

pub const REGEX_SIZE_LIMIT: usize = 1 << 20;

#[derive(Clone)]
pub struct RegraCompilada {
    pub nome: String,
    pub reescrever: bool,
    pub quando: QuandoCompilado,
    pub acoes: Vec<AcaoCompilada>,
}

#[derive(Clone, Default)]
pub struct QuandoCompilado {
    pub app: String,
    pub tipo: String,
    pub contem: String,
    pub regex: Option<Regex>,
}

#[derive(Clone)]
pub enum AcaoCompilada {
    Ignorar,
    LimparUrl,
    Aparar,
    Substituir { regex: Regex, para: String },
    Fixar,
}

pub fn compilar(arq: ArquivoRegras) -> (Vec<RegraCompilada>, Vec<String>) {
    let mut avisos = Vec::new();
    let mut out = Vec::new();
    let slice = if arq.regra.len() > MAX_REGRAS {
        avisos.push(format!(
            "Mais de {MAX_REGRAS} regras; só as primeiras {MAX_REGRAS} valem"
        ));
        &arq.regra[..MAX_REGRAS]
    } else {
        &arq.regra[..]
    };
    for (i, regra) in slice.iter().enumerate() {
        if !regra.ativa {
            // Regras desligadas ficam no arquivo mas não entram no motor.
            continue;
        }
        match compilar_uma(regra) {
            Ok(Some(r)) => out.push(r),
            Ok(None) => {}
            Err(msg) => avisos.push(format!("Regra {} ({:?}): {msg}", i + 1, regra.nome)),
        }
    }
    (out, avisos)
}

fn compilar_uma(regra: &RegraToml) -> Result<Option<RegraCompilada>, String> {
    if regra.nome.trim().is_empty() {
        return Err("nome vazio".into());
    }
    let quando = compilar_quando(&regra.quando)?;
    let acoes = compilar_fazer(regra)?;
    if acoes.is_empty() {
        return Ok(None);
    }
    Ok(Some(RegraCompilada {
        nome: regra.nome.clone(),
        reescrever: regra.reescrever,
        quando,
        acoes,
    }))
}

fn compilar_quando(q: &QuandoToml) -> Result<QuandoCompilado, String> {
    let regex = if q.regex.trim().is_empty() {
        None
    } else if q.regex.len() > MAX_REGEX_CHARS {
        return Err(format!(
            "regex do quando maior que {MAX_REGEX_CHARS} caracteres"
        ));
    } else {
        Some(compilar_regex(&q.regex)?)
    };
    Ok(QuandoCompilado {
        app: q.app.trim().to_ascii_lowercase(),
        tipo: q.tipo.trim().to_ascii_lowercase(),
        contem: q.contem.clone(),
        regex,
    })
}

fn compilar_fazer(regra: &RegraToml) -> Result<Vec<AcaoCompilada>, String> {
    let mut out = Vec::new();
    for item in &regra.fazer {
        match item {
            FazerToml::Nome(n) => {
                let nome = n.trim().to_ascii_lowercase();
                match nome.as_str() {
                    "ignorar" => out.push(AcaoCompilada::Ignorar),
                    "limpar_url" => out.push(AcaoCompilada::LimparUrl),
                    "aparar" => out.push(AcaoCompilada::Aparar),
                    "fixar" => out.push(AcaoCompilada::Fixar),
                    "substituir" => {
                        if regra.de.trim().is_empty() {
                            return Err("substituir sem campo de".into());
                        }
                        let rx = compilar_regex(&regra.de)?;
                        out.push(AcaoCompilada::Substituir {
                            regex: rx,
                            para: regra.para.clone(),
                        });
                    }
                    other => return Err(format!("ação desconhecida: {other}")),
                }
            }
            FazerToml::Tabela { acao, de, para } => {
                match acao.trim().to_ascii_lowercase().as_str() {
                    "substituir" => {
                        if de.trim().is_empty() {
                            return Err("substituir sem campo de".into());
                        }
                        let rx = compilar_regex(de)?;
                        out.push(AcaoCompilada::Substituir {
                            regex: rx,
                            para: para.clone(),
                        });
                    }
                    "ignorar" => out.push(AcaoCompilada::Ignorar),
                    "limpar_url" => out.push(AcaoCompilada::LimparUrl),
                    "aparar" => out.push(AcaoCompilada::Aparar),
                    "fixar" => out.push(AcaoCompilada::Fixar),
                    other => return Err(format!("ação desconhecida: {other}")),
                }
            }
        }
    }
    Ok(out)
}

pub fn compilar_regex(pat: &str) -> Result<Regex, String> {
    if pat.len() > MAX_REGEX_CHARS {
        return Err(format!("regex maior que {MAX_REGEX_CHARS} caracteres"));
    }
    RegexBuilder::new(pat)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| format!("regex inválida: {e}"))
}
