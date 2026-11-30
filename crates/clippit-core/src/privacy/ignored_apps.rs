/// Lista padrão de apps cujo conteúdo não deve entrar no histórico.
pub fn default_ignored_apps() -> Vec<String> {
    vec![
        "keepassxc".into(),
        "bitwarden".into(),
        "1password".into(),
        "enpass".into(),
        "proton-pass".into(),
        "lastpass".into(),
        "dashlane".into(),
        "keeper".into(),
        "buttercup".into(),
        "seahorse".into(),
        "org.gnome.World.Secrets".into(),
        "com.belmoussaoui.Authenticator".into(),
    ]
}

fn contem_sem_maiusculas(haystack: &str, needle: &str) -> bool {
    let h = haystack.to_lowercase();
    let n = needle.to_lowercase();
    !n.is_empty() && h.contains(&n)
}

/// Casamento sem diferenciar maiúsculas: `entrada` contida em `app_id` ou `wm_class`.
pub fn app_deve_ser_ignorado(app_id: &str, wm_class: &str, lista: &[String]) -> bool {
    lista
        .iter()
        .any(|item| contem_sem_maiusculas(app_id, item) || contem_sem_maiusculas(wm_class, item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keepassxc_pelo_wm_class() {
        assert!(app_deve_ser_ignorado(
            "",
            "keepassxc",
            &default_ignored_apps()
        ));
    }

    #[test]
    fn bitwarden_pelo_app_id() {
        assert!(app_deve_ser_ignorado(
            "com.bitwarden.desktop",
            "",
            &default_ignored_apps()
        ));
    }

    #[test]
    fn firefox_negativo() {
        assert!(!app_deve_ser_ignorado(
            "org.mozilla.firefox",
            "firefox",
            &default_ignored_apps()
        ));
    }

    #[test]
    fn maiusculas_ignoradas() {
        assert!(app_deve_ser_ignorado(
            "",
            "KeePassXC",
            &["keepassxc".into()]
        ));
    }
}
