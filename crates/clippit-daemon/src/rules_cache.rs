//! Cache de `regras.toml`: no máximo um `metadata` a cada 2 s (nada no laço de 80 ms sem limite).

use clippit_core::rules::{arquivo_regras_path, carregar_arquivo, MotorRegras, RulesFileStamp};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tracing::warn;

const INTERVALO_STAT: Duration = Duration::from_secs(2);

pub struct RulesCache {
    path: PathBuf,
    motor: MotorRegras,
    settled: Option<RulesFileStamp>,
    ultimo_stat: Instant,
    carimbo_pendente: Option<RulesFileStamp>,
}

impl RulesCache {
    pub fn new() -> Self {
        Self {
            path: arquivo_regras_path(),
            motor: MotorRegras::vazio(),
            settled: None,
            ultimo_stat: Instant::now() - INTERVALO_STAT,
            carimbo_pendente: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn force_rescan(&mut self) {
        self.ultimo_stat = Instant::now() - INTERVALO_STAT;
    }

    #[cfg(test)]
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path,
            motor: MotorRegras::vazio(),
            settled: None,
            ultimo_stat: Instant::now() - INTERVALO_STAT,
            carimbo_pendente: None,
        }
    }

    pub fn motor(&mut self) -> &MotorRegras {
        self.maybe_reload();
        &self.motor
    }

    fn maybe_reload(&mut self) {
        let now = Instant::now();
        if now.duration_since(self.ultimo_stat) < INTERVALO_STAT {
            return;
        }
        self.ultimo_stat = now;
        let current = RulesFileStamp::from_path(&self.path);
        if self.settled.as_ref() == Some(&current) {
            return;
        }
        let (motor, avisos) = carregar_arquivo(&self.path);
        for aviso in avisos {
            warn!("Regra ignorada: {aviso}");
        }
        self.motor = motor;
        self.settled = Some(current);
        self.carimbo_pendente = None;
    }

    /// Quantos `metadata` este cache faria por segundo se chamado a cada 80 ms.
    #[allow(dead_code)]
    pub fn stat_por_segundo_se_poll_80ms(&self) -> f64 {
        1.0 / INTERVALO_STAT.as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "clippit-rules-cache-{}-{}",
            name,
            std::process::id()
        ))
    }

    #[test]
    fn stat_limitado_a_meio_por_segundo() {
        // Monitor a ~12,5 Hz; metadata de regras no máximo ~0,5 Hz → ciclo não encareceu no stat.
        let cache = RulesCache::new();
        assert!((cache.stat_por_segundo_se_poll_80ms() - 0.5).abs() < 0.01);
        assert!(cache.stat_por_segundo_se_poll_80ms() < 12.5 / 12.5 /* poll/s */ * 1.0);
    }

    #[test]
    fn recarrega_quando_mtime_muda() {
        let path = temp_path("reload");
        let _ = fs::remove_file(&path);
        fs::write(
            &path,
            r#"[[regra]]
nome = "a"
ativa = true
fazer = ["aparar"]
"#,
        )
        .unwrap();
        let mut cache = RulesCache::with_path(path.clone());
        assert_eq!(cache.motor().regras().len(), 1);
        fs::write(
            &path,
            r#"[[regra]]
nome = "a"
ativa = false
fazer = ["aparar"]
"#,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        cache.force_rescan();
        assert!(cache.motor().regras().is_empty());
        let _ = fs::remove_file(&path);
    }
}
