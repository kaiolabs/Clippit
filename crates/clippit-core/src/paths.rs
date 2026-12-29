//! Diretórios compartilhados pelo serviço e pelos clientes, sobrescrevíveis em testes isolados.

use std::path::PathBuf;

fn app_dir(variable: &str, base: Option<PathBuf>) -> PathBuf {
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| base.unwrap_or_else(|| PathBuf::from(".")).join("clippit"))
}

pub fn data_dir() -> PathBuf {
    app_dir("CLIPPIT_DATA_DIR", dirs::data_local_dir())
}

pub fn config_dir() -> PathBuf {
    app_dir("CLIPPIT_CONFIG_DIR", dirs::config_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_directory_keeps_existing_layout() {
        assert_eq!(
            app_dir(
                "CLIPPIT_TEST_UNSET_PATH_VARIABLE",
                Some(PathBuf::from("/base"))
            ),
            PathBuf::from("/base/clippit")
        );
    }
}
