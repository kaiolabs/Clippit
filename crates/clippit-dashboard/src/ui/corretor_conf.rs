//! Regras puras para chaves do corretor.conf usadas na página Corretor.

use rust_i18n::t;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificarModo {
    Digitando,
    Frase,
    Manual,
}

pub fn parse_verificar_modo(s: &str) -> VerificarModo {
    match s.trim().to_lowercase().as_str() {
        "frase" => VerificarModo::Frase,
        "manual" => VerificarModo::Manual,
        "digitando" => VerificarModo::Digitando,
        _ => VerificarModo::Digitando,
    }
}

fn verificar_sozinho_desligado(verificar_sozinho: Option<&str>) -> bool {
    matches!(
        verificar_sozinho.map(str::trim).map(str::to_lowercase),
        Some(v) if matches!(
            v.as_str(),
            "false" | "0" | "nao" | "não" | "off" | "desligado"
        )
    )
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
    if verificar_sozinho_desligado(verificar_sozinho) {
        return VerificarModo::Manual;
    }
    match verificar_modo.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => parse_verificar_modo(v),
        None => VerificarModo::Digitando,
    }
}

pub const VERIFICAR_MODOS_ORDEM: [VerificarModo; 3] = [
    VerificarModo::Digitando,
    VerificarModo::Frase,
    VerificarModo::Manual,
];

pub fn rotulo_verificar_modo(m: VerificarModo) -> (String, String) {
    match m {
        VerificarModo::Digitando => (
            t!("dash.escrita.verificar_digitando").to_string(),
            t!("dash.escrita.verificar_digitando_desc").to_string(),
        ),
        VerificarModo::Frase => (
            t!("dash.escrita.verificar_frase").to_string(),
            t!("dash.escrita.verificar_frase_desc").to_string(),
        ),
        VerificarModo::Manual => (
            t!("dash.escrita.verificar_manual").to_string(),
            t!("dash.escrita.verificar_manual_desc").to_string(),
        ),
    }
}

pub const PAUSA_VALORES: [u32; 4] = [250, 500, 1000, 2000];

pub fn rotulo_pausa_preset(v: u32) -> String {
    match v {
        250 => t!("dash.escrita.pausa_250").to_string(),
        500 => t!("dash.escrita.pausa_500").to_string(),
        1000 => t!("dash.escrita.pausa_1000").to_string(),
        2000 => t!("dash.escrita.pausa_2000").to_string(),
        _ => t!("dash.escrita.pausa_custom", v = v).to_string(),
    }
}

pub fn clamp_pausa_ms(v: i64) -> u32 {
    v.clamp(150, 3000) as u32
}

pub fn pausa_ms_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(clamp_pausa_ms)
        .unwrap_or(500)
}

pub const TRECHO_VALORES: [u32; 7] = [8, 12, 16, 20, 24, 32, 40];

pub fn rotulo_trecho_preset(v: u32) -> String {
    match v {
        8 => t!("dash.escrita.trecho_8").to_string(),
        12 => t!("dash.escrita.trecho_12").to_string(),
        16 => t!("dash.escrita.trecho_16").to_string(),
        20 => t!("dash.escrita.trecho_20").to_string(),
        24 => t!("dash.escrita.trecho_24").to_string(),
        32 => t!("dash.escrita.trecho_32").to_string(),
        40 => t!("dash.escrita.trecho_40").to_string(),
        _ => t!("dash.escrita.trecho_custom", v = v).to_string(),
    }
}

pub fn clamp_trecho_palavras(v: i64) -> u32 {
    v.clamp(6, 40) as u32
}

pub fn trecho_palavras_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(clamp_trecho_palavras)
        .unwrap_or(16)
}

pub const IDLE_VALORES: [u32; 7] = [0, 30, 60, 120, 300, 900, 3600];

pub fn rotulo_idle_preset(v: u32) -> String {
    match v {
        0 => t!("dash.escrita.idle_nunca").to_string(),
        30 => t!("dash.escrita.idle_30").to_string(),
        60 => t!("dash.escrita.idle_60").to_string(),
        120 => t!("dash.escrita.idle_120").to_string(),
        300 => t!("dash.escrita.idle_300").to_string(),
        900 => t!("dash.escrita.idle_900").to_string(),
        3600 => t!("dash.escrita.idle_3600").to_string(),
        _ => t!("dash.escrita.idle_custom", v = v).to_string(),
    }
}

pub fn idle_seconds_de(texto: Option<&str>) -> u32 {
    match texto.and_then(|s| s.trim().parse::<i64>().ok()) {
        Some(n) if n < 0 => 60,
        Some(0) => 0,
        Some(n) if (1..=u32::MAX as i64).contains(&n) => n as u32,
        _ => 60,
    }
}

/// Lista de rótulos e valores de um `ComboRow` montada a partir do conf atual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListaCombo {
    pub rotulos: Vec<String>,
    pub valores_conf: Vec<String>,
    pub indice: usize,
}

pub fn rotulo_pausa_ms(v: u32) -> String {
    t!("dash.escrita.pausa_custom", v = v).to_string()
}

pub fn rotulo_palavras(v: u32) -> String {
    t!("dash.escrita.trecho_custom", v = v).to_string()
}

pub fn rotulo_idle_segundos(v: u32) -> String {
    t!("dash.escrita.idle_custom", v = v).to_string()
}

pub fn rotulo_selo_some_seg(v: u32) -> String {
    t!("dash.escrita.selo_some_custom", v = v).to_string()
}

pub fn rotulo_chave_personalizado(v: &str) -> String {
    t!("dash.escrita.selo_tamanho_custom", v = v).to_string()
}

fn inserir_personalizado_u32(
    valor: u32,
    presets: &[u32],
    rotulo_preset: fn(u32) -> String,
    rotulo_extra: fn(u32) -> String,
) -> (Vec<String>, Vec<String>, usize) {
    let mut rotulos: Vec<String> = presets.iter().map(|&n| rotulo_preset(n)).collect();
    let mut valores_conf: Vec<String> = presets.iter().map(|n| n.to_string()).collect();
    let pos = presets
        .iter()
        .position(|&n| n > valor)
        .unwrap_or(presets.len());
    rotulos.insert(pos, rotulo_extra(valor));
    valores_conf.insert(pos, valor.to_string());
    (rotulos, valores_conf, pos)
}

pub fn montar_combo_u32(
    valor: u32,
    presets: &[u32],
    rotulo_preset: fn(u32) -> String,
    rotulo_extra: fn(u32) -> String,
) -> ListaCombo {
    if let Some(i) = presets.iter().position(|&n| n == valor) {
        return ListaCombo {
            rotulos: presets.iter().map(|&n| rotulo_preset(n)).collect(),
            valores_conf: presets.iter().map(|n| n.to_string()).collect(),
            indice: i,
        };
    }
    let (rotulos, valores_conf, indice) =
        inserir_personalizado_u32(valor, presets, rotulo_preset, rotulo_extra);
    ListaCombo {
        rotulos,
        valores_conf,
        indice,
    }
}

pub fn montar_combo_str(
    valor: &str,
    presets: &[(&str, &str)],
    rotulo_extra: fn(&str) -> String,
) -> ListaCombo {
    if let Some(i) = presets.iter().position(|(k, _)| *k == valor) {
        return ListaCombo {
            rotulos: presets.iter().map(|(_, l)| (*l).to_string()).collect(),
            valores_conf: presets.iter().map(|(k, _)| (*k).to_string()).collect(),
            indice: i,
        };
    }
    let mut rotulos: Vec<String> = presets.iter().map(|(_, l)| (*l).to_string()).collect();
    let mut valores_conf: Vec<String> = presets.iter().map(|(k, _)| (*k).to_string()).collect();
    rotulos.push(rotulo_extra(valor));
    valores_conf.push(valor.to_string());
    let indice = rotulos.len() - 1;
    ListaCombo {
        rotulos,
        valores_conf,
        indice,
    }
}

pub fn montar_combo_idiomas(valor: &str) -> ListaCombo {
    let presets: Vec<(&str, String)> = IDIOMAS_VALORES
        .iter()
        .map(|id| (*id, rotulo_idioma_preset(id)))
        .collect();
    montar_combo_str_owned(valor, &presets, rotulo_idioma_preset)
}

pub fn montar_combo_threads(atual: Option<u32>, nucleos: u32) -> ListaCombo {
    let opts = rotulos_threads(nucleos);
    let mut rotulos: Vec<String> = opts.iter().map(|(_, l)| l.clone()).collect();
    let mut valores_conf: Vec<String> = opts
        .iter()
        .map(|(n, _)| {
            if *n == THREADS_AUTO {
                String::new()
            } else {
                n.to_string()
            }
        })
        .collect();
    match atual {
        None => ListaCombo {
            rotulos,
            valores_conf,
            indice: 0,
        },
        Some(n) => {
            if let Some(i) = opts.iter().position(|(v, _)| *v == n) {
                ListaCombo {
                    rotulos,
                    valores_conf,
                    indice: i,
                }
            } else {
                rotulos.insert(1, t!("dash.escrita.threads_custom", n = n).to_string());
                valores_conf.insert(1, n.to_string());
                ListaCombo {
                    rotulos,
                    valores_conf,
                    indice: 1,
                }
            }
        }
    }
}

pub fn selo_tamanho_bruto(texto: Option<&str>) -> String {
    texto
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("normal")
        .to_string()
}

pub fn selo_posicao_bruto(texto: Option<&str>) -> String {
    texto
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("abaixo")
        .to_string()
}

pub const THREADS_AUTO: u32 = 0;

pub fn threads_de(texto: Option<&str>) -> Option<u32> {
    let s = texto?.trim();
    if s.is_empty() {
        return None;
    }
    s.parse().ok()
}

pub fn nucleos_disp() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4)
        .max(1)
}

pub fn rotulos_threads(nucleos: u32) -> Vec<(u32, String)> {
    let max = nucleos.clamp(1, 8);
    let mut v = vec![(THREADS_AUTO, t!("dash.escrita.threads_auto").to_string())];
    for n in 1..=max {
        let rotulo = if n == 1 {
            t!("dash.escrita.thread_um").to_string()
        } else {
            t!("dash.escrita.thread_varias", n = n).to_string()
        };
        v.push((n, rotulo));
    }
    v
}

pub const IDIOMAS_VALORES: [&str; 2] = ["pt,en", "pt"];

pub fn rotulo_idioma_preset(id: &str) -> String {
    match id {
        "pt,en" => t!("dash.escrita.idiomas_pt_en").to_string(),
        "pt" => t!("dash.escrita.idiomas_pt").to_string(),
        outro => t!("dash.escrita.selo_tamanho_custom", v = outro).to_string(),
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

pub const SELO_TAMANHO_VALORES: [&str; 3] = ["compacto", "normal", "grande"];

pub fn rotulo_selo_tamanho(id: &str) -> String {
    match id {
        "compacto" => t!("dash.escrita.selo_tamanho_compacto").to_string(),
        "normal" => t!("dash.escrita.selo_tamanho_normal").to_string(),
        "grande" => t!("dash.escrita.selo_tamanho_grande").to_string(),
        outro => t!("dash.escrita.selo_tamanho_custom", v = outro).to_string(),
    }
}

pub const SELO_POSICAO_VALORES: [&str; 2] = ["abaixo", "acima"];

pub fn rotulo_selo_posicao(id: &str) -> String {
    match id {
        "abaixo" => t!("dash.escrita.selo_pos_abaixo").to_string(),
        "acima" => t!("dash.escrita.selo_pos_acima").to_string(),
        outro => t!("dash.escrita.selo_tamanho_custom", v = outro).to_string(),
    }
}

pub const SELO_SOME_VALORES: [u32; 5] = [0, 3, 5, 10, 30];

pub fn rotulo_selo_some_preset(v: u32) -> String {
    match v {
        0 => t!("dash.escrita.selo_some_0").to_string(),
        3 => t!("dash.escrita.selo_some_3").to_string(),
        5 => t!("dash.escrita.selo_some_5").to_string(),
        10 => t!("dash.escrita.selo_some_10").to_string(),
        30 => t!("dash.escrita.selo_some_30").to_string(),
        _ => rotulo_selo_some_seg(v),
    }
}

pub fn clamp_selo_some(v: i64) -> u32 {
    v.clamp(0, 60) as u32
}

pub fn selo_some_de(texto: Option<&str>) -> u32 {
    texto
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(clamp_selo_some)
        .unwrap_or(0)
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
    onde.replace("Vulkan1", &t!("dash.escrita.onde_gpu"))
        .replace("Vulkan", &t!("dash.escrita.onde_gpu"))
        .replace("cpu", &t!("dash.escrita.onde_cpu"))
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
        .rev()
        .filter(|l| !l.trim().is_empty())
        .find_map(parse_ultima_prova)
}

pub fn legenda_prova(r: &ResumoProva) -> String {
    t!(
        "dash.escrita.qualidade.prova_legenda",
        nota = r.nota,
        acertos = r.acertos,
        esperadas = r.esperadas,
        erradas = r.erradas,
        quando = r.quando,
        onde = traduzir_onde_prova(&r.onde)
    )
    .to_string()
}

pub fn montar_combo_str_owned(
    valor: &str,
    presets: &[(&str, String)],
    rotulo_extra: fn(&str) -> String,
) -> ListaCombo {
    if let Some(i) = presets.iter().position(|(k, _)| *k == valor) {
        return ListaCombo {
            rotulos: presets.iter().map(|(_, l)| l.clone()).collect(),
            valores_conf: presets.iter().map(|(k, _)| (*k).to_string()).collect(),
            indice: i,
        };
    }
    let mut rotulos: Vec<String> = presets.iter().map(|(_, l)| l.clone()).collect();
    let mut valores_conf: Vec<String> = presets.iter().map(|(k, _)| (*k).to_string()).collect();
    rotulos.push(rotulo_extra(valor));
    valores_conf.push(valor.to_string());
    let indice = rotulos.len() - 1;
    ListaCombo {
        rotulos,
        valores_conf,
        indice,
    }
}

pub fn montar_combo_selo_tamanho(valor: &str) -> ListaCombo {
    let presets: Vec<(&str, String)> = SELO_TAMANHO_VALORES
        .iter()
        .map(|id| (*id, rotulo_selo_tamanho(id)))
        .collect();
    montar_combo_str_owned(valor, &presets, rotulo_selo_tamanho)
}

pub fn montar_combo_selo_posicao(valor: &str) -> ListaCombo {
    let presets: Vec<(&str, String)> = SELO_POSICAO_VALORES
        .iter()
        .map(|id| (*id, rotulo_selo_posicao(id)))
        .collect();
    montar_combo_str_owned(valor, &presets, rotulo_selo_posicao)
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
    fn modo_legado_false_vence_verificar_modo() {
        assert_eq!(
            verificar_modo_de(Some("frase"), Some("false")),
            VerificarModo::Manual
        );
        assert_eq!(
            verificar_modo_de(Some("digitando"), Some("0")),
            VerificarModo::Manual
        );
    }

    #[test]
    fn modo_novo_normaliza_maiusculas() {
        assert_eq!(
            verificar_modo_de(Some("MANUAL"), Some("true")),
            VerificarModo::Manual
        );
        assert_eq!(
            verificar_modo_de(Some("FRASE"), Some("sim")),
            VerificarModo::Frase
        );
        assert_eq!(
            verificar_modo_de(Some("lixo"), Some("true")),
            VerificarModo::Digitando
        );
    }

    #[test]
    fn prova_jsonl_ignora_linha_truncada() {
        let hist = r#"{"nota":10,"acertos":1,"esperadas":1,"erradas":0,"quando":"a","onde":"b"}
{"nota":99,"acertos":"
"#;
        let r = ler_ultima_prova(hist).unwrap();
        assert_eq!(r.nota, "10");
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
        let t = montar_combo_threads(Some(99), 4);
        assert_eq!(t.valores_conf[t.indice], "99");
    }

    #[test]
    fn prova_json() {
        use crate::ui::testes_i18n::com_idioma;
        let ln = r#"{"nota":88.5,"acertos":40,"esperadas":45,"erradas":2,"quando":"2026-01-01","onde":"Vulkan1 com modelo.gguf"}"#;
        let r = parse_ultima_prova(ln).unwrap();
        assert_eq!(r.nota, "88.5");
        com_idioma("pt", || {
            assert!(legenda_prova(&r).contains("placa de vídeo"));
        });
    }

    #[test]
    fn idle_zero_e_invalidos() {
        assert_eq!(idle_seconds_de(Some("0")), 0);
        assert_eq!(idle_seconds_de(Some("45")), 45);
        assert_eq!(idle_seconds_de(Some("-1")), 60);
        assert_eq!(idle_seconds_de(Some("lixo")), 60);
        assert_eq!(idle_seconds_de(None), 60);
        assert_eq!(
            montar_combo_u32(0, &IDLE_VALORES, rotulo_idle_preset, rotulo_idle_segundos).indice,
            0
        );
    }

    #[test]
    fn combo_preserva_valor_fora_da_lista() {
        let l = montar_combo_u32(750, &PAUSA_VALORES, rotulo_pausa_preset, rotulo_pausa_ms);
        assert_eq!(l.valores_conf[l.indice], "750");
        assert!(l.rotulos[l.indice].contains("personalizado"));
        assert_eq!(
            montar_combo_u32(500, &PAUSA_VALORES, rotulo_pausa_preset, rotulo_pausa_ms).indice,
            1
        );
        let idle = montar_combo_u32(45, &IDLE_VALORES, rotulo_idle_preset, rotulo_idle_segundos);
        assert_eq!(idle.valores_conf[idle.indice], "45");
        assert!(idle.rotulos[idle.indice].contains("45 segundos"));
    }
}
