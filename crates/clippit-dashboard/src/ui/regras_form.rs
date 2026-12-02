//! Formatação e textos de erro das regras (usa i18n; lógica pura no `clippit-core::rules`).

use clippit_core::rules::{
    AcaoResumo, CondicaoResumo, ErroValidacao, PartesResumo, RegraToml, TipoConteudo,
};
use rust_i18n::t;

pub fn formatar_erro(e: &ErroValidacao) -> String {
    match e {
        ErroValidacao::NomeVazio => t!("dash.regras.err_name_empty").to_string(),
        ErroValidacao::LimiteRegras => t!("dash.regras.limit_rules").to_string(),
        ErroValidacao::RegexQuandoLonga | ErroValidacao::RegexSubstituirLonga => {
            t!("dash.regras.err_regex_long").to_string()
        }
        ErroValidacao::RegexQuandoInvalida(d)
        | ErroValidacao::RegexSubstituirInvalida(d)
        | ErroValidacao::Motor(d) => t!("dash.regras.err_regex_invalid", detail = d).to_string(),
        ErroValidacao::SubstituirSemPadrao => {
            t!("dash.regras.err_substitute_no_pattern").to_string()
        }
        ErroValidacao::SemAcoes => t!("dash.regras.err_no_actions").to_string(),
    }
}

fn tipo_label(tipo: TipoConteudo) -> String {
    match tipo {
        TipoConteudo::Texto => t!("dash.regras.type_text").to_string(),
        TipoConteudo::Url => t!("dash.regras.type_url").to_string(),
        TipoConteudo::Email => t!("dash.regras.type_email").to_string(),
        TipoConteudo::Cor => t!("dash.regras.type_color").to_string(),
        TipoConteudo::Codigo => t!("dash.regras.type_code").to_string(),
        TipoConteudo::Caminho => t!("dash.regras.type_path").to_string(),
    }
}

fn formatar_quando(partes: &[CondicaoResumo]) -> String {
    if partes.is_empty() || (partes.len() == 1 && matches!(partes[0], CondicaoResumo::Qualquer)) {
        return t!("dash.regras.summary_when_any").to_string();
    }
    partes
        .iter()
        .map(|c| match c {
            CondicaoResumo::Qualquer => t!("dash.regras.summary_when_any").to_string(),
            CondicaoResumo::App(a) => t!("dash.regras.summary_when_app", app = a).to_string(),
            CondicaoResumo::Tipo(t) => {
                t!("dash.regras.summary_when_type", tipo = tipo_label(*t)).to_string()
            }
            CondicaoResumo::Contem(s) => {
                t!("dash.regras.summary_when_contains", text = s).to_string()
            }
            CondicaoResumo::Regex => t!("dash.regras.summary_when_regex").to_string(),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn formatar_acoes(acoes: &[AcaoResumo]) -> String {
    if acoes.is_empty() {
        return String::new();
    }
    acoes
        .iter()
        .map(|a| match a {
            AcaoResumo::Ignorar => t!("dash.regras.summary_then_ignore").to_string(),
            AcaoResumo::LimparUrl => t!("dash.regras.summary_then_clean_url").to_string(),
            AcaoResumo::Aparar => t!("dash.regras.summary_then_trim").to_string(),
            AcaoResumo::Substituir => t!("dash.regras.summary_then_replace").to_string(),
            AcaoResumo::Fixar => t!("dash.regras.summary_then_pin").to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn formatar_resumo_regra(regra: &RegraToml, partes: &PartesResumo) -> String {
    let when = formatar_quando(&partes.condicoes);
    let then = formatar_acoes(&partes.acoes);
    let core = t!("dash.regras.summary_full", when = when, then = then).to_string();
    if regra.ativa {
        core
    } else {
        t!("dash.regras.summary_inactive", summary = core).to_string()
    }
}

pub fn indice_tipo_opcao(tipo: &str) -> u32 {
    match tipo.trim() {
        "" => 0,
        "texto" => 1,
        "url" => 2,
        "email" => 3,
        "cor" => 4,
        "codigo" | "código" => 5,
        "caminho" => 6,
        _ => 0,
    }
}

pub fn tipo_de_indice(idx: u32) -> String {
    match idx {
        0 => String::new(),
        1 => "texto".into(),
        2 => "url".into(),
        3 => "email".into(),
        4 => "cor".into(),
        5 => "codigo".into(),
        6 => "caminho".into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clippit_core::rules::{partes_resumo, FazerToml, QuandoToml};

    #[test]
    fn resumo_contem_aparar() {
        let r = RegraToml {
            nome: "A".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![FazerToml::Nome("aparar".into())],
            de: String::new(),
            para: String::new(),
        };
        let p = partes_resumo(&r);
        let s = formatar_resumo_regra(&r, &p);
        assert!(!s.is_empty());
    }
}
