use super::model::TipoConteudo;

/// Classificação conservadora: falso-positivo pior que falso-negativo.
pub fn classificar_tipo(texto: &str) -> TipoConteudo {
    let t = texto.trim();
    if t.is_empty() {
        return TipoConteudo::Texto;
    }
    if parece_url(t) {
        return TipoConteudo::Url;
    }
    if parece_email(t) {
        return TipoConteudo::Email;
    }
    if parece_cor(t) {
        return TipoConteudo::Cor;
    }
    if parece_caminho(t) {
        return TipoConteudo::Caminho;
    }
    if parece_codigo(t) {
        return TipoConteudo::Codigo;
    }
    TipoConteudo::Texto
}

fn parece_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    let Some(body) = rest else {
        return false;
    };
    if body.is_empty() {
        return false;
    }
    let host = body.split(&['/', '?', '#'][..]).next().unwrap_or("");
    host.contains('.') && !host.starts_with('.')
}

fn parece_email(s: &str) -> bool {
    if s.contains(char::is_whitespace) || s.len() > 254 {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

fn parece_cor(s: &str) -> bool {
    let t = s.trim();
    if t.starts_with('#') && (t.len() == 4 || t.len() == 7 || t.len() == 9) {
        return t.chars().skip(1).all(|c| c.is_ascii_hexdigit());
    }
    let lower = t.to_ascii_lowercase();
    lower.starts_with("rgb(") || lower.starts_with("rgba(") || lower.starts_with("hsl(")
}

fn parece_caminho(s: &str) -> bool {
    let t = s.trim();
    t.starts_with('/')
        || t.starts_with("~/")
        || t.starts_with("./")
        || t.starts_with("../")
        || (t.len() >= 3
            && t.as_bytes()[1] == b':'
            && t.as_bytes()[2] == b'\\'
            && t.as_bytes()[0].is_ascii_alphabetic())
}

fn parece_codigo(s: &str) -> bool {
    if !s.contains('\n') {
        return false;
    }
    let linhas = s.lines().take(40).collect::<Vec<_>>();
    if linhas.len() < 3 {
        return false;
    }
    let indentadas = linhas
        .iter()
        .filter(|l| l.starts_with("    ") || l.starts_with('\t'))
        .count();
    let simbolos = s.chars().filter(|c| "{}[]();".contains(*c)).count();
    indentadas >= 2 && simbolos >= 2
}
