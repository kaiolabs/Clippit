//! Regras puras para chaves do corretor.conf usadas na página Corretor.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificarModo {
    Digitando,
    Frase,
    Manual,
}

pub fn parse_verificar_modo(s: &str) -> VerificarModo {
    match s.trim() {
        "frase" => VerificarModo::Frase,
        "manual" => VerificarModo::Manual,
        _ => VerificarModo::Digitando,
    }
}

pub fn verificar_modo_conf(m: VerificarModo) -> &'static str {
    match m {
        VerificarModo::Digitando => "digitando",
        VerificarModo::Frase => "frase",
        VerificarModo::Manual => "manual",
    }
}

pub fn verificar_sozinho_para(m: VerificarModo) -> bool {
    m != VerificarModo::Manual
}

/// Lê o modo a partir das chaves `verificar_modo` (nova) e `verificar_sozinho` (legado).
pub fn verificar_modo_de(
    verificar_modo: Option<&str>,
    verificar_sozinho: Option<&str>,
) -> VerificarModo {
    if let Some(v) = verificar_modo.filter(|s| !s.trim().is_empty()) {
        return parse_verificar_modo(v);
    }
    let manual = matches!(
        verificar_sozinho.map(str::trim),
        Some("false") | Some("0") | Some("nao") | Some("não")
    );
    if manual {
        VerificarModo::Manual
    } else {
        VerificarModo::Digitando
    }
}

pub const VERIFICAR_MODOS: [(VerificarModo, &str, &str); 3] = [
    (
        VerificarModo::Digitando,
        "Enquanto digito",
        "Verifica depois de uma pausa sem teclas",
    ),
    (
        VerificarModo::Frase,
        "Ao fim da frase",
        "Só trechos já terminados (. ! ? …) ou que o cursor deixou",
    ),
    (
        VerificarModo::Manual,
        "Só ao clicar",
        "Verifica só no selo ou no atalho de sugestões",
    ),
];

pub const PAUSA_OPCOES: [(u32, &str); 4] = [
    (250, "Rápida (250 ms)"),
    (500, "Normal (500 ms)"),
    (1000, "Calma (1 s)"),
    (2000, "Bem calma (2 s)"),
];

pub fn clamp_pausa_ms(v: i64) -> u32 {
    v.clamp(150, 3000) as u32
}

pub fn pausa_ms_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(clamp_pausa_ms)
        .unwrap_or(500)
}

pub fn indice_pausa(v: u32) -> usize {
    PAUSA_OPCOES
        .iter()
        .position(|(n, _)| *n == v)
        .unwrap_or_else(|| opção_mais_próxima(v, &PAUSA_OPCOES).1)
}

pub const TRECHO_OPCOES: [(u32, &str); 7] = [
    (8, "8 palavras (rápido)"),
    (12, "12 palavras"),
    (16, "16 palavras (padrão)"),
    (20, "20 palavras"),
    (24, "24 palavras"),
    (32, "32 palavras"),
    (40, "40 palavras (mais contexto)"),
];

pub fn clamp_trecho_palavras(v: i64) -> u32 {
    v.clamp(6, 40) as u32
}

pub fn trecho_palavras_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(clamp_trecho_palavras)
        .unwrap_or(16)
}

pub fn indice_trecho(v: u32) -> usize {
    TRECHO_OPCOES
        .iter()
        .position(|(n, _)| *n == v)
        .unwrap_or_else(|| opção_mais_próxima(v, &TRECHO_OPCOES).1)
}

pub const IDLE_OPCOES: [(u32, &str); 6] = [
    (30, "30 segundos"),
    (60, "1 minuto"),
    (120, "2 minutos"),
    (300, "5 minutos"),
    (900, "15 minutos"),
    (3600, "1 hora"),
];

pub fn idle_seconds_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(60)
}

pub fn indice_idle(v: u32) -> usize {
    IDLE_OPCOES
        .iter()
        .position(|(n, _)| *n == v)
        .unwrap_or_else(|| opção_mais_próxima(v, &IDLE_OPCOES).1)
}

pub const THREADS_AUTO: u32 = 0;

pub fn threads_de(texto: Option<&str>) -> Option<u32> {
    let s = texto?.trim();
    if s.is_empty() {
        return None;
    }
    s.parse().ok()
}

pub fn clamp_threads(v: u32, nucleos: u32) -> u32 {
    let max = nucleos.clamp(1, 8);
    v.clamp(1, max)
}

pub fn nucleos_disp() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4)
        .max(1)
}

pub fn rotulos_threads(nucleos: u32) -> Vec<(u32, String)> {
    let max = nucleos.clamp(1, 8);
    let mut v = vec![(THREADS_AUTO, "Automático".to_string())];
    for n in 1..=max {
        v.push((
            n,
            format!("{n} {}", if n == 1 { "thread" } else { "threads" }),
        ));
    }
    v
}

pub fn indice_threads(atual: Option<u32>, nucleos: u32) -> usize {
    match atual {
        None => 0,
        Some(n) => clamp_threads(n, nucleos) as usize,
    }
}

pub const IDIOMAS_OPCOES: [(&str, &str); 2] = [
    ("pt,en", "Português e inglês (recomendado)"),
    ("pt", "Só português"),
];

pub fn idiomas_corretor_de(texto: Option<&str>) -> &'static str {
    match texto.map(str::trim) {
        Some("pt") => "pt",
        _ => "pt,en",
    }
}

pub fn indice_idiomas(v: &str) -> usize {
    if v == "pt" {
        1
    } else {
        0
    }
}

/// Normaliza um identificador de app para a lista `apps_ignorados`.
pub fn normalizar_app_id(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_lowercase();
    s = s.trim_end_matches(".desktop").to_string();
    s.retain(|c| !c.is_whitespace());
    if s.is_empty() {
        return None;
    }
    Some(s)
}

pub fn parse_apps_ignorados(texto: &str) -> Vec<String> {
    let mut out = Vec::new();
    for parte in texto.split(',') {
        if let Some(id) = normalizar_app_id(parte) {
            if !out.iter().any(|x| x == &id) {
                out.push(id);
            }
        }
    }
    out
}

pub fn formatar_apps_ignorados(apps: &[String]) -> String {
    apps.join(",")
}

pub fn adicionar_app(lista: &[String], novo: &str) -> Vec<String> {
    let mut v = lista.to_vec();
    if let Some(id) = normalizar_app_id(novo) {
        if !v.iter().any(|x| x == &id) {
            v.push(id);
        }
    }
    v
}

pub fn remover_app(lista: &[String], id: &str) -> Vec<String> {
    let alvo = normalizar_app_id(id).unwrap_or_else(|| id.to_string());
    lista.iter().filter(|a| **a != alvo).cloned().collect()
}

pub const SELO_TAMANHO_OPCOES: [(&str, &str); 3] = [
    ("compacto", "Compacto (só ícone)"),
    ("normal", "Normal"),
    ("grande", "Grande"),
];

pub fn selo_tamanho_de(texto: Option<&str>) -> &'static str {
    match texto.map(str::trim) {
        Some("compacto") => "compacto",
        Some("grande") => "grande",
        _ => "normal",
    }
}

pub const SELO_POSICAO_OPCOES: [(&str, &str); 2] = [
    ("abaixo", "Abaixo do cursor (padrão)"),
    ("acima", "Acima do cursor"),
];

pub fn selo_posicao_de(texto: Option<&str>) -> &'static str {
    match texto.map(str::trim) {
        Some("acima") => "acima",
        _ => "abaixo",
    }
}

pub const SELO_SOME_OPCOES: [(u32, &str); 5] = [
    (0, "Nunca"),
    (3, "3 segundos"),
    (5, "5 segundos"),
    (10, "10 segundos"),
    (30, "30 segundos"),
];

pub fn clamp_selo_some(v: i64) -> u32 {
    v.clamp(0, 60) as u32
}

pub fn selo_some_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(clamp_selo_some)
        .unwrap_or(0)
}

pub fn indice_selo_some(v: u32) -> usize {
    SELO_SOME_OPCOES
        .iter()
        .position(|(n, _)| *n == v)
        .unwrap_or(0)
}

fn opção_mais_próxima(v: u32, opcoes: &[(u32, &str)]) -> (u32, usize) {
    let (i, (n, _)) = opcoes
        .iter()
        .enumerate()
        .min_by_key(|(_, (n, _))| n.abs_diff(v))
        .unwrap_or((0, &opcoes[0]));
    (*n, i)
}

#[derive(Debug, Clone)]
pub struct ResumoProva {
    pub nota: String,
    pub acertos: String,
    pub esperadas: String,
    pub erradas: String,
    pub quando: String,
    pub onde: String,
}

pub fn traduzir_onde_prova(onde: &str) -> String {
    onde.replace("Vulkan1", "placa de vídeo")
        .replace("Vulkan", "placa de vídeo")
        .replace("cpu", "processador")
}

pub fn parse_ultima_prova(linha: &str) -> Option<ResumoProva> {
    let v: Value = serde_json::from_str(linha.trim()).ok()?;
    let strv = |k| v.get(k).and_then(|x| x.as_str()).unwrap_or("?").to_string();
    let nota = v
        .get("nota")
        .map(|x| {
            if let Some(n) = x.as_f64() {
                n.to_string()
            } else {
                x.as_str().unwrap_or("?").to_string()
            }
        })
        .unwrap_or_else(|| "?".into());
    Some(ResumoProva {
        nota,
        acertos: strv("acertos"),
        esperadas: strv("esperadas"),
        erradas: strv("erradas"),
        quando: strv("quando"),
        onde: strv("onde"),
    })
}

pub fn ler_ultima_prova(historico: &str) -> Option<ResumoProva> {
    historico
        .lines()
        .rfind(|l| !l.trim().is_empty())
        .and_then(parse_ultima_prova)
}

pub fn legenda_prova(r: &ResumoProva) -> String {
    format!(
        "{} de 100 · {} de {} correções certas · {} trocas erradas · {} · com {}",
        r.nota,
        r.acertos,
        r.esperadas,
        r.erradas,
        r.quando,
        traduzir_onde_prova(&r.onde)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modo_legado_manual() {
        assert_eq!(
            verificar_modo_de(None, Some("false")),
            VerificarModo::Manual
        );
        assert_eq!(
            verificar_modo_de(None, Some("true")),
            VerificarModo::Digitando
        );
    }

    #[test]
    fn modo_novo_precede_legado() {
        assert_eq!(
            verificar_modo_de(Some("frase"), Some("false")),
            VerificarModo::Frase
        );
    }

    #[test]
    fn pausa_e_trecho_clamp() {
        assert_eq!(pausa_ms_de(Some("100")), 150);
        assert_eq!(pausa_ms_de(Some("5000")), 3000);
        assert_eq!(pausa_ms_de(None), 500);
        assert_eq!(trecho_palavras_de(Some("3")), 6);
        assert_eq!(trecho_palavras_de(Some("99")), 40);
    }

    #[test]
    fn apps_normalizacao() {
        assert_eq!(
            normalizar_app_id(" Org.Gnome.Terminal.desktop "),
            Some("org.gnome.terminal".into())
        );
        let mut v = parse_apps_ignorados("a, A, b");
        assert_eq!(v, vec!["a", "b"]);
        v = adicionar_app(&v, "C");
        assert_eq!(v, vec!["a", "b", "c"]);
        v = remover_app(&v, "B");
        assert_eq!(v, vec!["a", "c"]);
    }

    #[test]
    fn threads_vazio_e_automatico() {
        assert_eq!(threads_de(Some("")), None);
        assert_eq!(threads_de(None), None);
        assert_eq!(threads_de(Some("4")), Some(4));
        assert_eq!(clamp_threads(99, 4), 4);
    }

    #[test]
    fn prova_json() {
        let ln = r#"{"nota":88.5,"acertos":40,"esperadas":45,"erradas":2,"quando":"2026-01-01","onde":"Vulkan1 com modelo.gguf"}"#;
        let r = parse_ultima_prova(ln).unwrap();
        assert_eq!(r.nota, "88.5");
        assert!(legenda_prova(&r).contains("placa de vídeo"));
    }
}
