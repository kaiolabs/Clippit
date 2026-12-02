//! A linha do tempo da captura, para achar onde o tempo vai quando o Alt+P demora a abrir.
//!
//! Só escreve algo com `CLIPPIT_CAPTURA_DEBUG=1`. Quem nos abre (a extensão do GNOME) pode passar em
//! `CLIPPIT_CAPTURA_T0` o instante da tecla no relógio monotônico, em µs (o mesmo `g_get_monotonic_time` nos dois
//! processos): aí cada linha mostra os milissegundos desde a tecla. Sem ele, contam desde o início deste processo.

use gtk::glib;
use std::sync::OnceLock;

/// O instante zero da linha do tempo (µs, relógio monotônico).
static ORIGEM: OnceLock<i64> = OnceLock::new();

pub fn depurando() -> bool {
    std::env::var_os("CLIPPIT_CAPTURA_DEBUG").is_some_and(|v| !v.is_empty())
}

/// O zero da linha do tempo: o instante da tecla, se `t0` o traz e ele faz sentido (número, nem do futuro);
/// senão o instante `agora`.
fn escolher_origem(t0: Option<&str>, agora: i64) -> i64 {
    t0.and_then(|texto| texto.trim().parse::<i64>().ok())
        .filter(|t0| (0..=agora).contains(t0))
        .unwrap_or(agora)
}

/// Fixa o zero da linha do tempo. É a primeira coisa do `main`.
pub fn iniciar() {
    let t0 = std::env::var("CLIPPIT_CAPTURA_T0").ok();
    let _ = ORIGEM.set(escolher_origem(t0.as_deref(), glib::monotonic_time()));
}

/// Escreve `+123 ms evento` no stderr (só com a depuração ligada).
pub fn marcar(evento: &str) {
    if !depurando() {
        return;
    }
    let origem = ORIGEM.get().copied().unwrap_or_else(glib::monotonic_time);
    eprintln!(
        "clippit-captura: +{} ms {evento}",
        (glib::monotonic_time() - origem) / 1000
    );
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_origem_e_a_tecla_quando_o_valor_serve() {
        assert_eq!(escolher_origem(Some("1500"), 9_000), 1500);
        assert_eq!(escolher_origem(Some(" 1500\n"), 9_000), 1500);
        assert_eq!(escolher_origem(Some("9000"), 9_000), 9_000);
    }

    #[test]
    fn sem_valor_bom_a_origem_e_o_inicio_do_processo() {
        assert_eq!(escolher_origem(None, 9_000), 9_000);
        assert_eq!(escolher_origem(Some("logo"), 9_000), 9_000);
        assert_eq!(escolher_origem(Some(""), 9_000), 9_000);
        // Do futuro ou negativo não é uma tecla de verdade (o relógio é outro): vale o início do processo.
        assert_eq!(escolher_origem(Some("9001"), 9_000), 9_000);
        assert_eq!(escolher_origem(Some("-5"), 9_000), 9_000);
    }
}
