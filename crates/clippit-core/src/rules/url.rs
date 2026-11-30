/// Remove parâmetros de rastreamento conhecidos; preserva query restante e fragmento.
pub fn limpar_url(url: &str) -> String {
    let (base, fragment) = match url.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (url, None),
    };
    let (prefix, query) = match base.split_once('?') {
        Some((p, q)) => (p, q),
        None => return url.to_string(),
    };
    if query.is_empty() {
        return url.to_string();
    }
    let host = prefix
        .strip_prefix("https://")
        .or_else(|| prefix.strip_prefix("http://"))
        .and_then(|r| r.split('/').next())
        .unwrap_or("")
        .to_ascii_lowercase();
    let youtube = host.contains("youtube.com") || host == "youtu.be";

    let mut kept = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let key = pair.split('=').next().unwrap_or(pair);
        let key_lower = key.to_ascii_lowercase();
        if rastreador(&key_lower, youtube) {
            continue;
        }
        kept.push(pair);
    }
    let mut out = if kept.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}?{}", kept.join("&"))
    };
    if let Some(f) = fragment {
        if !f.is_empty() {
            out.push('#');
            out.push_str(f);
        }
    }
    out
}

fn rastreador(key: &str, youtube: bool) -> bool {
    if key.starts_with("utm_") {
        return true;
    }
    matches!(key, "fbclid" | "gclid" | "mc_eid" | "igshid" | "ref_src")
        || (youtube && matches!(key, "si" | "feature"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_utm_preserva_query_e_fragmento() {
        let u = "https://exemplo.com/p?id=7&utm_source=x&fbclid=y#sec";
        let limpo = limpar_url(u);
        assert_eq!(limpo, "https://exemplo.com/p?id=7#sec");
    }

    #[test]
    fn sem_query_intacto() {
        let u = "https://exemplo.com/padrao";
        assert_eq!(limpar_url(u), u);
    }

    #[test]
    fn utm_maiusculas() {
        let u = "https://x.com/?UTM_Campaign=z&a=1";
        assert_eq!(limpar_url(u), "https://x.com/?a=1");
    }

    #[test]
    fn unicode_e_percent() {
        let u = "https://exemplo.com/x?q=%C3%A1&utm_medium=m";
        assert_eq!(limpar_url(u), "https://exemplo.com/x?q=%C3%A1");
    }
}
