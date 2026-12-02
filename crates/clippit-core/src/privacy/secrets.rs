//! Detecção de conteúdo sensível por formato (alta precisão, poucos falsos positivos).

use regex::Regex;
use std::sync::LazyLock;

static PEM_PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^-----BEGIN ([A-Z0-9 ]+)?PRIVATE KEY-----[\s\S]*-----END ([A-Z0-9 ]+)?PRIVATE KEY-----$")
        .expect("regex pem")
});

static AWS_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(AKIA|ASIA)[0-9A-Z]{16}$").expect("regex aws"));

static GITHUB_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^gh[pousr]_[A-Za-z0-9_]{36,}$").expect("regex github"));

static OPENAI_SK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^sk-[A-Za-z0-9_-]{20,}$").expect("regex sk"));

static ANTHROPIC_SK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^sk-ant-[A-Za-z0-9_-]{20,}$").expect("regex sk-ant"));

static SLACK_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^xox[abprs]-[A-Za-z0-9-]{10,}$").expect("regex slack"));

static GOOGLE_API: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^AIza[0-9A-Za-z_-]{35}$").expect("regex google"));

static CARD_DIGITS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9][0-9 \-]{11,22}[0-9]$").expect("regex card"));

pub(super) fn luhn_ok(digits: &str) -> bool {
    let nums: Vec<u32> = digits
        .chars()
        .filter(|c| c.is_ascii_digit())
        .filter_map(|c| c.to_digit(10))
        .collect();
    let len = nums.len();
    if !(13..=19).contains(&len) {
        return false;
    }
    let mut sum = 0u32;
    let parity = len % 2;
    for (i, &d) in nums.iter().enumerate() {
        let mut n = d;
        if i % 2 == parity {
            n *= 2;
            if n > 9 {
                n -= 9;
            }
        }
        sum += n;
    }
    sum.is_multiple_of(10)
}

fn check_single_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if PEM_PRIVATE.is_match(t) {
        return true;
    }
    if AWS_KEY.is_match(t) {
        return true;
    }
    if GITHUB_TOKEN.is_match(t) {
        return true;
    }
    if ANTHROPIC_SK.is_match(t) {
        return true;
    }
    if OPENAI_SK.is_match(t) {
        return true;
    }
    if SLACK_TOKEN.is_match(t) {
        return true;
    }
    if GOOGLE_API.is_match(t) {
        return true;
    }
    if CARD_DIGITS.is_match(t) {
        let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        return luhn_ok(&digits);
    }
    false
}

/// `true` se o texto inteiro (ou cada linha não vazia, para PEM multilinha) parece um segredo.
pub fn texto_parece_segredo(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Chave PEM multilinha: o bloco inteiro precisa casar.
    if trimmed.contains("-----BEGIN") && trimmed.contains("PRIVATE KEY-----") {
        return PEM_PRIVATE.is_match(trimmed);
    }
    // Uma linha = o segredo inteiro.
    if !trimmed.contains('\n') {
        return check_single_line(trimmed);
    }
    false
}

static JWT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*$").expect("regex jwt")
});

/// Chave com prefixo do serviço (`pina_…`, `glpat-…`, `npm_…`, `hf_…`): letras, um separador e um miolo longo.
static CHAVE_COM_PREFIXO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z]{2,10}[_-][A-Za-z0-9_-]{20,}$").expect("regex prefixo"));

/// Um bloco só de letras, números e `+ = _ -` (base64 de token), sem espaços.
static BLOCO_ALEATORIO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9+=_-]{32,256}$").expect("regex bloco"));

fn tem_maiuscula(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_uppercase())
}
fn tem_minuscula(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_lowercase())
}
fn tem_digito(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

/// Por que o texto parece um segredo, em palavras para a pessoa (`None` = não parece).
///
/// É mais liberal que `texto_parece_segredo`, que decide o que o Clippit deixa de gravar e por isso só aceita
/// formatos de alta precisão. Aqui o resultado só vira uma sugestão ("isto parece uma chave, quer guardar no
/// cofre?"), então um falso positivo custa pouco: a pessoa ignora a sugestão.
pub fn motivo_de_segredo(text: &str) -> Option<&'static str> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains("-----BEGIN") && t.contains("PRIVATE KEY-----") {
        return PEM_PRIVATE
            .is_match(t)
            .then_some("parece uma chave privada");
    }
    // Número de cartão tem espaços: confere antes de recusar texto com espaço.
    if CARD_DIGITS.is_match(t) {
        let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        return luhn_ok(&digits).then_some("parece um número de cartão");
    }
    if t.contains('\n') || t.contains(' ') {
        return None;
    }
    if AWS_KEY.is_match(t) {
        return Some("parece uma chave da AWS");
    }
    if GITHUB_TOKEN.is_match(t) {
        return Some("parece um token do GitHub");
    }
    if ANTHROPIC_SK.is_match(t) || OPENAI_SK.is_match(t) {
        return Some("parece uma chave de API");
    }
    if SLACK_TOKEN.is_match(t) {
        return Some("parece um token do Slack");
    }
    if GOOGLE_API.is_match(t) {
        return Some("parece uma chave de API do Google");
    }
    if JWT.is_match(t) {
        return Some("parece um token JWT");
    }
    if CHAVE_COM_PREFIXO.is_match(t) {
        // O miolo de uma chave de verdade mistura letras e números e quase não tem hífen; um nome de
        // branch ("feature-algo-muito-longo-123") tem vários hífens e palavras inteiras.
        let miolo = t
            .split_once(['_', '-'])
            .map(|(_, resto)| resto)
            .unwrap_or(t);
        let hifens = miolo.matches('-').count();
        if tem_digito(miolo) && (tem_maiuscula(miolo) || tem_minuscula(miolo)) && hifens <= 2 {
            return Some("parece uma chave de acesso");
        }
    }
    if BLOCO_ALEATORIO.is_match(t) && tem_maiuscula(t) && tem_minuscula(t) && tem_digito(t) {
        return Some("parece uma chave ou token");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Junta pedaços para o exemplo não aparecer como um segredo contínuo no código-fonte.
    fn junta(partes: &[&str]) -> String {
        partes.concat()
    }

    #[test]
    fn aws_positivo() {
        assert!(texto_parece_segredo(&junta(&["AK", "IAIOSFODNN7EXAMPLE"])));
        assert!(texto_parece_segredo("ASIAIOSFODNN7EXAMPLE"));
    }

    #[test]
    fn aws_negativo() {
        assert!(!texto_parece_segredo("AKIA curto"));
        assert!(!texto_parece_segredo(&junta(&[
            "doc com AK",
            "IAIOSFODNN7EXAMPLE no meio"
        ])));
    }

    #[test]
    fn github_positivo() {
        assert!(texto_parece_segredo(&junta(&[
            "gh",
            "p_123456789012345678901234567890123456"
        ])));
    }

    #[test]
    fn github_negativo_uuid() {
        assert!(!texto_parece_segredo(
            "550e8400-e29b-41d4-a716-446655440000"
        ));
    }

    #[test]
    fn sk_positivo() {
        assert!(texto_parece_segredo("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(texto_parece_segredo(&junta(&[
            "sk-",
            "ant-abcdefghijklmnopqrstuvwxyz"
        ])));
    }

    #[test]
    fn slack_positivo() {
        assert!(texto_parece_segredo(&junta(&[
            "xo",
            "xb-1234567890-abcdefghijklmnop"
        ])));
    }

    #[test]
    fn google_positivo() {
        assert!(texto_parece_segredo(&junta(&[
            "AI",
            "zaSyD-AbCdEfGhIjKlMnOpQrStUvWxYz01234"
        ])));
    }

    #[test]
    fn cartao_luhn() {
        assert!(texto_parece_segredo("4111 1111 1111 1111"));
        assert!(!texto_parece_segredo("4111 1111 1111 1112"));
    }

    #[test]
    fn jwt_nao_entra() {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert!(!texto_parece_segredo(jwt));
    }

    #[test]
    fn hash_git_negativo() {
        assert!(!texto_parece_segredo(
            "96e5c92a1b2c3d4e5f6789012345678901234abcd"
        ));
    }

    #[test]
    fn isbn_negativo() {
        assert!(!texto_parece_segredo("978-0-306-40615-7"));
    }

    #[test]
    fn telefone_negativo() {
        assert!(!texto_parece_segredo("+55 11 98765-4321"));
    }

    #[test]
    fn pem_positivo() {
        let pem =
            "-----BEGIN OPENSSH PRIVATE KEY-----\nYm9keQ==\n-----END OPENSSH PRIVATE KEY-----";
        assert!(texto_parece_segredo(pem));
    }

    #[test]
    fn motivo_reconhece_os_formatos_conhecidos() {
        assert_eq!(
            motivo_de_segredo(&junta(&["AK", "IAIOSFODNN7EXAMPLE"])),
            Some("parece uma chave da AWS")
        );
        assert_eq!(
            motivo_de_segredo(&junta(&["gh", "p_123456789012345678901234567890123456"])),
            Some("parece um token do GitHub")
        );
        assert_eq!(
            motivo_de_segredo(&junta(&["sk-", "or-v1-0123456789abcdef0123456789abcdef"])),
            Some("parece uma chave de API")
        );
        assert_eq!(
            motivo_de_segredo("4111 1111 1111 1111"),
            Some("parece um número de cartão")
        );
        assert_eq!(
            motivo_de_segredo(
                "-----BEGIN OPENSSH PRIVATE KEY-----\nYm9keQ==\n-----END OPENSSH PRIVATE KEY-----"
            ),
            Some("parece uma chave privada")
        );
    }

    #[test]
    fn motivo_inclui_jwt_e_chaves_com_prefixo_que_o_filtro_de_gravacao_deixa_passar() {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert!(!texto_parece_segredo(jwt));
        assert_eq!(motivo_de_segredo(jwt), Some("parece um token JWT"));

        // Formato de chave com prefixo de serviço (montada em pedaços: não é uma chave de verdade).
        let chave = junta(&["pi", "na_", "Ab12Cd34Ef56Gh78Ij90Kl12Mn34Op56"]);
        assert!(!texto_parece_segredo(&chave));
        assert_eq!(
            motivo_de_segredo(&chave),
            Some("parece uma chave de acesso")
        );
        let outra = junta(&["gl", "pat-", "aB3dE6gH9jK2mN5pQ8sT"]);
        assert_eq!(
            motivo_de_segredo(&outra),
            Some("parece uma chave de acesso")
        );
    }

    #[test]
    fn motivo_bloco_aleatorio_longo() {
        let bloco = junta(&["aB3dE6gH9jK2mN5pQ8sT1vW4yZ7cF0hJ3kM6"]);
        assert_eq!(motivo_de_segredo(&bloco), Some("parece uma chave ou token"));
    }

    #[test]
    fn motivo_nao_sugere_texto_comum() {
        for texto in [
            "",
            "   ",
            "oi, tudo bem?",
            "https://github.com/kaiolabs/Clippit/pull/21",
            "550e8400-e29b-41d4-a716-446655440000",
            "96e5c92a1b2c3d4e5f6789012345678901234abcd",
            "feature-algo-muito-longo-com-varias-palavras-123",
            "/home/usuario/Documentos/relatorio-final-2026.pdf",
            "isto é uma frase comprida mas com espaços, então não é uma chave",
            "978-0-306-40615-7",
            "+55 11 98765-4321",
            "linha 1\nlinha 2",
            "4111 1111 1111 1112",
            "minhaFuncaoMuitoLongaDeVerdadeSemDigitos",
        ] {
            assert_eq!(motivo_de_segredo(texto), None, "{texto:?}");
        }
    }

    #[test]
    fn tudo_o_que_o_filtro_de_gravacao_barra_tambem_e_sugerido() {
        for texto in [
            junta(&["AK", "IAIOSFODNN7EXAMPLE"]),
            junta(&["sk-", "abcdefghijklmnopqrstuvwxyz"]),
            junta(&["xo", "xb-1234567890-abcdefghijklmnop"]),
            junta(&["AI", "zaSyD-AbCdEfGhIjKlMnOpQrStUvWxYz01234"]),
            "4111 1111 1111 1111".to_string(),
        ] {
            assert!(texto_parece_segredo(&texto));
            assert!(motivo_de_segredo(&texto).is_some(), "{texto:?}");
        }
    }
}
