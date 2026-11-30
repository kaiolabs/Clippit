use anyhow::Result;
use clippit_core::Config;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tracing::warn;

/// Carimbo do arquivo de configuração (mtime + tamanho), ou ausência do arquivo.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ConfigFileStamp {
    Missing,
    Present { modified: SystemTime, len: u64 },
}

impl ConfigFileStamp {
    fn from_path(path: &Path) -> Self {
        match std::fs::metadata(path) {
            Ok(meta) => Self::Present {
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                len: meta.len(),
            },
            Err(_) => Self::Missing,
        }
    }
}

/// Cache de configuração com um `metadata` por poll; recarrega só quando o carimbo muda.
pub struct ConfigCache {
    path: PathBuf,
    load: Box<dyn FnMut() -> Result<Config> + Send>,
    config: Config,
    /// Carimbo já refletido em `config` ou tratado após falha de leitura.
    settled: Option<ConfigFileStamp>,
    /// Evita `warn!` repetido para o mesmo carimbo inválido.
    warned_stamp: Option<ConfigFileStamp>,
}

impl ConfigCache {
    /// Cache de produção: caminho padrão e `Config::load`.
    pub fn new() -> Self {
        let path = Config::config_path();
        Self::with_loader(path, Config::load)
    }

    /// Construtor injetável (testes e produção).
    pub fn with_loader(
        path: PathBuf,
        load: impl FnMut() -> Result<Config> + Send + 'static,
    ) -> Self {
        Self {
            path,
            load: Box::new(load),
            config: Config::default(),
            settled: None,
            warned_stamp: None,
        }
    }

    pub fn get(&mut self) -> &Config {
        let current = ConfigFileStamp::from_path(&self.path);

        if self.settled.as_ref() == Some(&current) {
            return &self.config;
        }

        match (self.load)() {
            Ok(cfg) => {
                self.config = cfg;
                // Carimbo de antes da carga: mudança durante o load é detectada no poll seguinte.
                // `Config::load` pode criar o arquivo com `current == Missing`; o próximo `get`
                // recarrega uma vez e estabiliza.
                self.settled = Some(current.clone());
                self.warned_stamp = None;
            }
            Err(e) => {
                if self.settled.is_none() {
                    self.config = Config::default();
                }
                if self.warned_stamp.as_ref() != Some(&current) {
                    warn!("Failed to reload config (keeping last good): {}", e);
                    self.warned_stamp = Some(current.clone());
                }
                self.settled = Some(current);
            }
        }

        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    fn temp_config_path(suffix: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "clippit-config-cache-{}-{}",
            suffix,
            std::process::id()
        ))
    }

    fn write_valid(path: &Path, max_history: usize) {
        fs::write(
            path,
            format!("[general]\nmax_history_items = {max_history}\n"),
        )
        .unwrap();
    }

    fn cache_with_counter(path: PathBuf) -> (ConfigCache, Arc<AtomicU32>) {
        let loads = Arc::new(AtomicU32::new(0));
        let loads_in_closure = Arc::clone(&loads);
        let path_for_load = path.clone();
        let cache = ConfigCache::with_loader(path, move || {
            loads_in_closure.fetch_add(1, Ordering::SeqCst);
            Config::load_from(&path_for_load)
        });
        (cache, loads)
    }

    fn load_count(loads: &AtomicU32) -> u32 {
        loads.load(Ordering::SeqCst)
    }

    #[test]
    fn first_get_loads_once_subsequent_unchanged_do_not_reload() {
        let path = temp_config_path("stable");
        let _ = fs::remove_file(&path);
        write_valid(&path, 10);

        let (mut cache, loads) = cache_with_counter(path.clone());
        assert_eq!(cache.get().general.max_history_items, 10);
        assert_eq!(load_count(&loads), 1);

        for _ in 0..5 {
            assert_eq!(cache.get().general.max_history_items, 10);
        }
        assert_eq!(load_count(&loads), 1);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn stamp_change_reloads_and_exposes_new_value() {
        let path = temp_config_path("change");
        let _ = fs::remove_file(&path);
        write_valid(&path, 5);

        let (mut cache, loads) = cache_with_counter(path.clone());
        assert_eq!(cache.get().general.max_history_items, 5);
        assert_eq!(load_count(&loads), 1);

        write_valid(&path, 500);
        assert_eq!(cache.get().general.max_history_items, 500);
        assert_eq!(load_count(&loads), 2);

        assert_eq!(cache.get().general.max_history_items, 500);
        assert_eq!(load_count(&loads), 2);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn parse_failure_keeps_last_good_until_stamp_changes() {
        let path = temp_config_path("bad-parse");
        let _ = fs::remove_file(&path);
        write_valid(&path, 30);

        let (mut cache, loads) = cache_with_counter(path.clone());
        assert_eq!(cache.get().general.max_history_items, 30);
        assert_eq!(load_count(&loads), 1);

        fs::write(&path, "not valid {{{ toml").unwrap();
        assert_eq!(cache.get().general.max_history_items, 30);
        assert_eq!(load_count(&loads), 2);

        for _ in 0..4 {
            assert_eq!(cache.get().general.max_history_items, 30);
        }
        assert_eq!(load_count(&loads), 2);

        write_valid(&path, 500);
        assert_eq!(cache.get().general.max_history_items, 500);
        assert_eq!(load_count(&loads), 3);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn first_get_with_bad_file_uses_default() {
        let path = temp_config_path("bad-first");
        let _ = fs::remove_file(&path);
        fs::write(&path, "[[[invalid").unwrap();

        let (mut cache, loads) = cache_with_counter(path.clone());
        assert_eq!(cache.get().general.max_history_items, 100);
        assert_eq!(load_count(&loads), 1);

        for _ in 0..3 {
            assert_eq!(cache.get().general.max_history_items, 100);
        }
        assert_eq!(load_count(&loads), 1);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn file_disappears_and_reappears() {
        let path = temp_config_path("vanish");
        let _ = fs::remove_file(&path);
        write_valid(&path, 40);

        let (mut cache, loads) = cache_with_counter(path.clone());
        assert_eq!(cache.get().general.max_history_items, 40);
        assert_eq!(load_count(&loads), 1);

        let _ = fs::remove_file(&path);
        // Arquivo sumiu: carimbo muda; load falha — mantém último bom.
        assert_eq!(cache.get().general.max_history_items, 40);
        assert_eq!(load_count(&loads), 2);
        assert_eq!(cache.get().general.max_history_items, 40);
        assert_eq!(load_count(&loads), 2);

        write_valid(&path, 500);
        assert_eq!(cache.get().general.max_history_items, 500);
        assert_eq!(load_count(&loads), 3);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn loader_creates_file_on_first_get_reloads_once_then_stable() {
        use std::sync::atomic::AtomicBool;

        let path = temp_config_path("create-on-load");
        let _ = fs::remove_file(&path);

        let loads = Arc::new(AtomicU32::new(0));
        let loads_in_closure = Arc::clone(&loads);
        let path_for_load = path.clone();
        let created = Arc::new(AtomicBool::new(false));
        let created_in_closure = Arc::clone(&created);

        let mut cache = ConfigCache::with_loader(path.clone(), move || {
            loads_in_closure.fetch_add(1, Ordering::SeqCst);
            if !created_in_closure.swap(true, Ordering::SeqCst) {
                write_valid(&path_for_load, 77);
            }
            Config::load_from(&path_for_load)
        });

        assert_eq!(cache.get().general.max_history_items, 77);
        assert_eq!(load_count(&loads), 1);

        assert_eq!(cache.get().general.max_history_items, 77);
        assert_eq!(load_count(&loads), 2);

        for _ in 0..4 {
            assert_eq!(cache.get().general.max_history_items, 77);
        }
        assert_eq!(load_count(&loads), 2);

        let _ = fs::remove_file(&path);
    }
}
