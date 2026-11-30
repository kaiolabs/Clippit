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

fn luhn_ok(digits: &str) -> bool {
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
}
