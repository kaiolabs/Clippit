//! Validação e utilitários do formulário de regras (sem GTK).

use super::compile::compilar_regex;
use super::model::{
    ArquivoRegras, FazerToml, RegraToml, TipoConteudo, MAX_REGEX_CHARS, MAX_REGRAS,
};
use super::MotorRegras;

/// Tamanho máximo do texto no diálogo “Testar…”.
pub const MAX_TEXTO_TESTE: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoverDirecao {
    Cima,
    Baixo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroValidacao {
    NomeVazio,
    LimiteRegras,
    RegexQuandoLonga,
    RegexQuandoInvalida(String),
    RegexSubstituirLonga,
    RegexSubstituirInvalida(String),
    SubstituirSemPadrao,
    SemAcoes,
    Motor(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CondicaoResumo {
    Qualquer,
    App(String),
    Tipo(TipoConteudo),
    Contem(String),
    Regex,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcaoResumo {
    Ignorar,
    LimparUrl,
    Aparar,
    Substituir,
    Fixar,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartesResumo {
    pub condicoes: Vec<CondicaoResumo>,
    pub acoes: Vec<AcaoResumo>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AcoesForm {
    pub ignorar: bool,
    pub limpar_url: bool,
    pub aparar: bool,
    pub substituir: bool,
    pub fixar: bool,
}

pub fn acoes_de_regra(regra: &RegraToml) -> AcoesForm {
    let mut f = AcoesForm::default();
    for item in &regra.fazer {
        match item {
            FazerToml::Nome(n) => match n.trim().to_ascii_lowercase().as_str() {
                "ignorar" => f.ignorar = true,
                "limpar_url" => f.limpar_url = true,
                "aparar" => f.aparar = true,
                "substituir" => f.substituir = true,
                "fixar" => f.fixar = true,
                _ => {}
            },
            FazerToml::Tabela { acao, .. } => match acao.trim().to_ascii_lowercase().as_str() {
                "ignorar" => f.ignorar = true,
                "limpar_url" => f.limpar_url = true,
                "aparar" => f.aparar = true,
                "substituir" => f.substituir = true,
                "fixar" => f.fixar = true,
                _ => {}
            },
        }
    }
    f
}

pub fn regra_com_acoes(regra: &RegraToml, acoes: &AcoesForm) -> RegraToml {
    let mut r = regra.clone();
    let mut fazer = Vec::new();
    if acoes.ignorar {
        fazer.push(FazerToml::Nome("ignorar".into()));
    } else {
        if acoes.limpar_url {
            fazer.push(FazerToml::Nome("limpar_url".into()));
        }
        if acoes.aparar {
            fazer.push(FazerToml::Nome("aparar".into()));
        }
        if acoes.substituir {
            fazer.push(FazerToml::Nome("substituir".into()));
        }
        if acoes.fixar {
            fazer.push(FazerToml::Nome("fixar".into()));
        }
    }
    r.fazer = fazer;
    if !acoes.substituir {
        r.de.clear();
        r.para.clear();
    }
    r
}

pub fn validar_regex_campo(pat: &str) -> Option<ErroValidacao> {
    let t = pat.trim();
    if t.is_empty() {
        return None;
    }
    if t.len() > MAX_REGEX_CHARS {
        return Some(ErroValidacao::RegexQuandoLonga);
    }
    compilar_regex(t)
        .err()
        .map(ErroValidacao::RegexQuandoInvalida)
}

pub fn validar_regex_substituir(pat: &str) -> Option<ErroValidacao> {
    let t = pat.trim();
    if t.is_empty() {
        return None;
    }
    if t.len() > MAX_REGEX_CHARS {
        return Some(ErroValidacao::RegexSubstituirLonga);
    }
    compilar_regex(t)
        .err()
        .map(ErroValidacao::RegexSubstituirInvalida)
}

pub fn validar_regra(regra: &RegraToml) -> Vec<ErroValidacao> {
    let mut erros = Vec::new();
    if regra.nome.trim().is_empty() {
        erros.push(ErroValidacao::NomeVazio);
    }
    let acoes = acoes_de_regra(regra);
    if !acoes.ignorar && !acoes.limpar_url && !acoes.aparar && !acoes.substituir && !acoes.fixar {
        erros.push(ErroValidacao::SemAcoes);
    }
    if acoes.substituir && regra.de.trim().is_empty() {
        erros.push(ErroValidacao::SubstituirSemPadrao);
    }
    if let Some(e) = validar_regex_campo(&regra.quando.regex) {
        erros.push(e);
    }
    if acoes.substituir {
        if let Some(e) = validar_regex_substituir(&regra.de) {
            erros.push(e);
        }
    }
    let (_, avisos) = MotorRegras::from_arquivo(ArquivoRegras {
        regra: vec![regra.clone()],
    });
    for a in avisos {
        erros.push(ErroValidacao::Motor(a));
    }
    erros
}

pub fn pode_adicionar_regra(qtd: usize) -> bool {
    qtd < MAX_REGRAS
}

pub fn reordenar(regras: &mut [RegraToml], idx: usize, dir: MoverDirecao) -> bool {
    let novo = match dir {
        MoverDirecao::Cima if idx > 0 => idx - 1,
        MoverDirecao::Baixo if idx + 1 < regras.len() => idx + 1,
        _ => return false,
    };
    regras.swap(idx, novo);
    true
}

pub fn alternar_ativa(regras: &mut [RegraToml], idx: usize) -> Option<bool> {
    let r = regras.get_mut(idx)?;
    r.ativa = !r.ativa;
    Some(r.ativa)
}

pub fn partes_resumo(regra: &RegraToml) -> PartesResumo {
    let mut condicoes = Vec::new();
    let q = &regra.quando;
    let vazio = q.app.trim().is_empty()
        && q.tipo.trim().is_empty()
        && q.contem.is_empty()
        && q.regex.trim().is_empty();
    if vazio {
        condicoes.push(CondicaoResumo::Qualquer);
    } else {
        if !q.app.trim().is_empty() {
            condicoes.push(CondicaoResumo::App(q.app.trim().to_string()));
        }
        if let Some(t) = TipoConteudo::parse(&q.tipo) {
            condicoes.push(CondicaoResumo::Tipo(t));
        }
        if !q.contem.is_empty() {
            condicoes.push(CondicaoResumo::Contem(q.contem.clone()));
        }
        if !q.regex.trim().is_empty() {
            condicoes.push(CondicaoResumo::Regex);
        }
    }
    let acoes = acoes_de_regra(regra);
    let mut acao_out = Vec::new();
    if acoes.ignorar {
        acao_out.push(AcaoResumo::Ignorar);
    } else {
        if acoes.limpar_url {
            acao_out.push(AcaoResumo::LimparUrl);
        }
        if acoes.aparar {
            acao_out.push(AcaoResumo::Aparar);
        }
        if acoes.substituir {
            acao_out.push(AcaoResumo::Substituir);
        }
        if acoes.fixar {
            acao_out.push(AcaoResumo::Fixar);
        }
    }
    PartesResumo {
        condicoes,
        acoes: acao_out,
    }
}

pub fn adicionar_sugestoes(arq: &mut ArquivoRegras, sug: ArquivoRegras) {
    for r in sug.regra {
        if !arq.regra.iter().any(|x| x.nome == r.nome) {
            arq.regra.push(r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::QuandoToml;
    use super::*;

    fn regra_min() -> RegraToml {
        RegraToml {
            nome: "R".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![FazerToml::Nome("aparar".into())],
            de: String::new(),
            para: String::new(),
        }
    }

    #[test]
    fn nome_vazio_falha() {
        let mut r = regra_min();
        r.nome = "   ".into();
        let e = validar_regra(&r);
        assert!(e.contains(&ErroValidacao::NomeVazio));
    }

    #[test]
    fn substituir_sem_de_falha() {
        let mut r = regra_min();
        r.fazer = vec![FazerToml::Nome("substituir".into())];
        let e = validar_regra(&r);
        assert!(e.contains(&ErroValidacao::SubstituirSemPadrao));
    }

    #[test]
    fn regex_unicode_valida() {
        let pat = r"\p{L}+";
        assert!(validar_regex_campo(pat).is_none());
    }

    #[test]
    fn regex_invalida_ao_vivo() {
        let e = validar_regex_campo("[(");
        assert!(matches!(e, Some(ErroValidacao::RegexQuandoInvalida(_))));
    }

    #[test]
    fn regex_longa() {
        let pat = "a".repeat(MAX_REGEX_CHARS + 1);
        assert_eq!(
            validar_regex_campo(&pat),
            Some(ErroValidacao::RegexQuandoLonga)
        );
    }

    #[test]
    fn reordenar_bordas() {
        let mut v = vec![regra_min(), regra_min()];
        assert!(!reordenar(&mut v, 0, MoverDirecao::Cima));
        assert!(!reordenar(&mut v, 1, MoverDirecao::Baixo));
        assert!(reordenar(&mut v, 1, MoverDirecao::Cima));
    }

    #[test]
    fn ignorar_sobre_acoes() {
        let r = RegraToml {
            nome: "I".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![
                FazerToml::Nome("ignorar".into()),
                FazerToml::Nome("aparar".into()),
            ],
            de: String::new(),
            para: String::new(),
        };
        let p = partes_resumo(&r);
        assert_eq!(p.acoes, vec![AcaoResumo::Ignorar]);
    }

    #[test]
    fn resumo_app_e_tipo() {
        let r = RegraToml {
            nome: "F".into(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml {
                app: "firefox".into(),
                tipo: "url".into(),
                ..Default::default()
            },
            fazer: vec![
                FazerToml::Nome("limpar_url".into()),
                FazerToml::Nome("aparar".into()),
            ],
            de: String::new(),
            para: String::new(),
        };
        let p = partes_resumo(&r);
        assert!(matches!(p.condicoes[0], CondicaoResumo::App(_)));
        assert!(matches!(
            p.condicoes[1],
            CondicaoResumo::Tipo(TipoConteudo::Url)
        ));
        assert_eq!(p.acoes.len(), 2);
    }

    #[test]
    fn limite_100_no_form() {
        assert!(!pode_adicionar_regra(MAX_REGRAS));
        assert!(pode_adicionar_regra(MAX_REGRAS - 1));
    }

    #[test]
    fn acoes_form_roundtrip() {
        let r = regra_min();
        let af = acoes_de_regra(&r);
        let r2 = regra_com_acoes(&r, &af);
        assert_eq!(r.fazer, r2.fazer);
    }
}
