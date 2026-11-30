//! Pausa antes de tentar de novo gravar um conteúdo que falhou.
//!
//! Sem ela, uma falha de gravação (disco cheio, banco travado…) seria repetida a cada poll de 80 ms: uma
//! linha de erro e uma ida ao banco 12 vezes por segundo enquanto o conteúdo continuasse na área de
//! transferência. Com ela, o mesmo conteúdo só é tentado de novo depois de [`SAVE_RETRY_DELAY`]; um conteúdo
//! diferente nunca espera.

use std::time::{Duration, Instant};

/// Quanto esperar antes de tentar de novo gravar o mesmo conteúdo que falhou.
pub const SAVE_RETRY_DELAY: Duration = Duration::from_secs(5);

/// Lembra qual conteúdo falhou ao ser gravado e até quando vale esperar antes de tentar de novo.
///
/// Só a falha mais recente importa: ela descreve o que está na área de transferência agora.
#[derive(Debug)]
pub struct RetryGate<K> {
    pending: Option<(K, Instant)>,
}

impl<K> Default for RetryGate<K> {
    fn default() -> Self {
        Self { pending: None }
    }
}

impl<K: PartialEq> RetryGate<K> {
    /// Registra que gravar `key` falhou em `now`; só vale tentar de novo depois de `delay`.
    /// Substitui a falha anterior, se houver.
    pub fn failed(&mut self, key: K, now: Instant, delay: Duration) {
        self.pending = Some((key, now + delay));
    }

    /// `true` enquanto `key` é o conteúdo que falhou e a pausa ainda não acabou.
    pub fn should_wait(&self, key: &K, now: Instant) -> bool {
        matches!(&self.pending, Some((failed, retry_at)) if failed == key && now < *retry_at)
    }

    /// Esquece a falha: o conteúdo foi gravado, descartado de vez ou deixou de ser o atual.
    pub fn clear(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELAY: Duration = Duration::from_secs(5);

    #[test]
    fn nothing_waits_before_any_failure() {
        let gate = RetryGate::<String>::default();
        assert!(!gate.should_wait(&"a".to_string(), Instant::now()));
    }

    #[test]
    fn the_failed_content_waits_until_the_deadline() {
        let t0 = Instant::now();
        let mut gate = RetryGate::default();
        gate.failed("a".to_string(), t0, DELAY);

        assert!(gate.should_wait(&"a".to_string(), t0));
        assert!(gate.should_wait(&"a".to_string(), t0 + Duration::from_millis(4_999)));
    }

    #[test]
    fn the_retry_is_allowed_exactly_at_the_deadline() {
        let t0 = Instant::now();
        let mut gate = RetryGate::default();
        gate.failed("a".to_string(), t0, DELAY);

        assert!(!gate.should_wait(&"a".to_string(), t0 + DELAY));
        assert!(!gate.should_wait(&"a".to_string(), t0 + DELAY + Duration::from_secs(60)));
    }

    #[test]
    fn different_content_never_waits() {
        let t0 = Instant::now();
        let mut gate = RetryGate::default();
        gate.failed("a".to_string(), t0, DELAY);

        assert!(!gate.should_wait(&"b".to_string(), t0));
    }

    #[test]
    fn a_new_failure_replaces_the_previous_one() {
        let t0 = Instant::now();
        let mut gate = RetryGate::default();
        gate.failed("a".to_string(), t0, DELAY);
        gate.failed("b".to_string(), t0 + Duration::from_secs(1), DELAY);

        assert!(!gate.should_wait(&"a".to_string(), t0 + Duration::from_secs(2)));
        assert!(gate.should_wait(&"b".to_string(), t0 + Duration::from_secs(2)));
        // O prazo de "b" conta a partir da falha de "b", não da de "a".
        assert!(gate.should_wait(&"b".to_string(), t0 + Duration::from_millis(5_999)));
        assert!(!gate.should_wait(&"b".to_string(), t0 + Duration::from_secs(6)));
    }

    #[test]
    fn clear_forgets_the_failure() {
        let t0 = Instant::now();
        let mut gate = RetryGate::default();
        gate.failed("a".to_string(), t0, DELAY);
        gate.clear();

        assert!(!gate.should_wait(&"a".to_string(), t0));
    }

    #[test]
    fn works_with_any_comparable_key() {
        let t0 = Instant::now();
        let mut gate = RetryGate::default();
        gate.failed((1920_u32, 1080_u32, 42_u64), t0, DELAY);

        assert!(gate.should_wait(&(1920, 1080, 42), t0));
        assert!(!gate.should_wait(&(1920, 1080, 43), t0));
    }
}
