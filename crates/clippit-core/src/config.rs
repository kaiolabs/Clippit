use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub general: GeneralConfig,
    pub hotkeys: HotkeyConfig,
    pub ui: UiConfig,
    pub search: SearchConfig,
    pub features: FeaturesConfig,
    pub privacy: PrivacyConfig,
    #[serde(default)]
    pub history: HistoryConfig,
    pub advanced: AdvancedConfig,
    #[serde(default)]
    pub autocomplete: AutocompleteConfig,
    #[serde(default)]
    pub ocr: OCRConfig,
    #[serde(default)]
    pub vault: VaultConfig,
    #[serde(default)]
    pub captura: CapturaConfig,
}

/// Captura de tela (`clippit-captura`, Alt+P). Quem desliga o recurso (vem ligado) e escolhe a tecla é o `corretor.conf`
/// (`captura`, `atalho_captura`), porque a extensão e o Quickshell só leem aquele arquivo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CapturaConfig {
    /// Pasta onde "Salvar" grava a imagem. Vazia = `Clippit` dentro da pasta Imagens do usuário.
    #[serde(default)]
    pub pasta: String,

    /// Formato do arquivo salvo: `png` ou `jpg`.
    #[serde(default = "default_captura_formato")]
    pub formato: String,

    /// Fecha a captura depois de copiar ou salvar.
    #[serde(default = "default_true")]
    pub fechar_ao_copiar: bool,

    /// Mostra as ações de IA (ler texto, esconder dados sensíveis, perguntar, traduzir) na barra da captura.
    #[serde(default = "default_true")]
    pub ia_acoes: bool,
}

impl Default for CapturaConfig {
    fn default() -> Self {
        Self {
            pasta: String::new(),
            formato: default_captura_formato(),
            fechar_ao_copiar: default_true(),
            ia_acoes: default_true(),
        }
    }
}

impl CapturaConfig {
    /// A pasta de verdade: a configurada (com `~` aceito) ou `Imagens/Clippit`.
    pub fn pasta_efetiva(&self) -> PathBuf {
        let escolhida = self.pasta.trim();
        if let Some(resto) = escolhida.strip_prefix('~') {
            let home = dirs::home_dir().unwrap_or_default();
            return home.join(resto.trim_start_matches('/'));
        }
        if !escolhida.is_empty() {
            return PathBuf::from(escolhida);
        }
        dirs::picture_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Pictures")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Clippit")
    }

    /// `png` ou `jpg`; qualquer outra coisa vira `png`.
    pub fn formato_valido(&self) -> &'static str {
        match self.formato.trim().to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => "jpg",
            _ => "png",
        }
    }
}

fn default_captura_formato() -> String {
    "png".to_string()
}

/// Cofre do histórico (PR E).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultConfig {
    /// Minutos sem uso até o cofre travar sozinho (0 = só trava quando você mandar ou a tela bloquear).
    #[serde(default = "default_vault_auto_lock_minutes")]
    pub auto_lock_minutes: u32,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            auto_lock_minutes: default_vault_auto_lock_minutes(),
        }
    }
}

fn default_vault_auto_lock_minutes() -> u32 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryConfig {
    #[serde(default = "default_true")]
    pub store_source_title: bool,

    #[serde(default = "default_true")]
    pub store_html: bool,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            store_source_title: default_true(),
            store_html: default_true(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default = "default_max_history")]
    pub max_history_items: usize,

    #[serde(default = "default_poll_interval")]
    pub poll_interval_ms: u64,

    #[serde(default = "default_max_text_size")]
    pub max_text_size: usize,

    #[serde(default = "default_max_image_size")]
    pub max_image_size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyConfig {
    #[serde(default = "default_hotkey_modifier")]
    pub show_history_modifier: String,

    #[serde(default = "default_hotkey_key")]
    pub show_history_key: String,

    pub show_history_alt_modifier: Option<String>,
    pub show_history_alt_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default = "default_theme")]
    pub theme: String,

    #[serde(default = "default_language")]
    pub language: String,

    #[serde(default = "default_font_family")]
    pub font_family: String,

    #[serde(default = "default_font_size")]
    pub font_size: u32,

    #[serde(default = "default_true")]
    pub show_notifications: bool,

    pub colors: UiColors,
    pub window: WindowConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiColors {
    pub dark: ThemeColors,
    pub light: ThemeColors,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeColors {
    pub background: String,
    pub foreground: String,
    pub selection: String,
    pub border: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowConfig {
    #[serde(default = "default_window_width")]
    pub width: u32,

    #[serde(default = "default_window_height")]
    pub max_height: u32,

    #[serde(default = "default_window_position")]
    pub position: String,

    #[serde(default = "default_window_opacity")]
    pub opacity: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchConfig {
    #[serde(default = "default_enable_suggestions")]
    pub enable_suggestions: bool,

    #[serde(default = "default_max_suggestions")]
    pub max_suggestions: usize,

    #[serde(default = "default_focus_search_modifier")]
    pub focus_search_modifier: String,

    #[serde(default = "default_focus_search_key")]
    pub focus_search_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeaturesConfig {
    #[serde(default = "default_true")]
    pub capture_text: bool,

    #[serde(default = "default_true")]
    pub capture_images: bool,

    #[serde(default = "default_false")]
    pub capture_files: bool,

    #[serde(default = "default_false")]
    pub sync_enabled: bool,

    #[serde(default = "default_true")]
    pub enable_ocr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyConfig {
    #[serde(default = "default_true")]
    pub ignore_sensitive_apps: bool,

    #[serde(default = "default_ignored_apps_list")]
    pub ignored_apps: Vec<String>,

    #[serde(default = "default_true")]
    pub detect_secrets: bool,

    #[serde(default = "default_false")]
    pub clear_on_exit: bool,

    #[serde(default)]
    pub auto_delete_days: u32,

    #[serde(default = "default_enable_image_capture")]
    pub enable_image_capture: bool,

    #[serde(default = "default_max_image_size_mb")]
    pub max_image_size_mb: u32,
}

fn default_ignored_apps_list() -> Vec<String> {
    crate::privacy::default_ignored_apps()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvancedConfig {
    #[serde(default = "default_log_level")]
    pub log_level: String,

    pub database_path: Option<String>,
    pub ipc_socket: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutocompleteConfig {
    /// Habilitar autocomplete global
    #[serde(default = "default_autocomplete_enabled")]
    pub enabled: bool,

    /// Número máximo de sugestões a mostrar
    #[serde(default = "default_autocomplete_max_suggestions")]
    pub max_suggestions: usize,

    /// Número mínimo de caracteres para acionar autocomplete
    #[serde(default = "default_autocomplete_min_chars")]
    pub min_chars: usize,

    /// Delay em ms antes de mostrar sugestões
    #[serde(default = "default_autocomplete_delay_ms")]
    pub delay_ms: u64,

    /// Mostrar autocomplete em campos de senha
    #[serde(default = "default_false")]
    pub show_in_passwords: bool,

    /// Apps onde autocomplete deve ser ignorado
    #[serde(default = "default_autocomplete_ignored_apps")]
    pub ignored_apps: Vec<String>,

    /// Hotkey modifier para ativar/desativar autocomplete temporariamente
    #[serde(default = "default_autocomplete_toggle_modifier")]
    pub toggle_modifier: String,

    /// Hotkey key para ativar/desativar autocomplete temporariamente
    #[serde(default = "default_autocomplete_toggle_key")]
    pub toggle_key: String,

    /// Configurações de IA (Fase 2 - futuro)
    #[serde(default)]
    pub ai: AutocompleteAIConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutocompleteAIConfig {
    /// Habilitar sugestões via IA
    #[serde(default = "default_false")]
    pub enabled: bool,

    /// Provider de IA (local, openai, anthropic)
    #[serde(default = "default_ai_provider")]
    pub provider: String,

    /// Modelo de IA
    #[serde(default = "default_ai_model")]
    pub model: String,

    /// API Key (se necessário)
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OCRConfig {
    /// Idiomas para OCR (ex: "por+eng" para português e inglês)
    #[serde(default = "default_ocr_languages")]
    pub languages: String,

    /// Timeout para processamento OCR (segundos)
    #[serde(default = "default_ocr_timeout")]
    pub timeout_seconds: u64,
}

impl Default for OCRConfig {
    fn default() -> Self {
        Self {
            languages: default_ocr_languages(),
            timeout_seconds: default_ocr_timeout(),
        }
    }
}

// Default functions
fn default_max_history() -> usize {
    100
}
fn default_poll_interval() -> u64 {
    200
}
fn default_max_text_size() -> usize {
    10 * 1024 * 1024
}
fn default_max_image_size() -> usize {
    50 * 1024 * 1024
}
fn default_hotkey_modifier() -> String {
    "super".to_string()
}
fn default_hotkey_key() -> String {
    "v".to_string()
}
fn default_theme() -> String {
    "system".to_string()
}
fn default_language() -> String {
    "en".to_string()
}
fn default_font_family() -> String {
    "Nunito".to_string()
}
fn default_font_size() -> u32 {
    14
}
fn default_window_width() -> u32 {
    600
}
fn default_window_height() -> u32 {
    400
}
fn default_window_position() -> String {
    "center".to_string()
}
fn default_window_opacity() -> f32 {
    0.95
}
fn default_log_level() -> String {
    "info".to_string()
}
fn default_true() -> bool {
    true
}
fn default_false() -> bool {
    false
}
fn default_enable_image_capture() -> bool {
    true
}
fn default_max_image_size_mb() -> u32 {
    10
}
fn default_enable_suggestions() -> bool {
    true
}
fn default_max_suggestions() -> usize {
    3
}
fn default_focus_search_modifier() -> String {
    "ctrl".to_string()
}
fn default_focus_search_key() -> String {
    "p".to_string()
}

// Autocomplete defaults
fn default_autocomplete_enabled() -> bool {
    false
} // ⚠️ DESATIVADO POR PADRÃO (feature avançada)
fn default_autocomplete_max_suggestions() -> usize {
    3
}
fn default_autocomplete_min_chars() -> usize {
    2
}
fn default_autocomplete_delay_ms() -> u64 {
    300
}
fn default_autocomplete_ignored_apps() -> Vec<String> {
    vec![
        "gnome-terminal".to_string(),
        "tilix".to_string(),
        "keepassxc".to_string(),
        "bitwarden".to_string(),
        "1password".to_string(),
    ]
}
fn default_autocomplete_toggle_modifier() -> String {
    "CTRL".to_string()
}
fn default_autocomplete_toggle_key() -> String {
    "ALT".to_string()
}
fn default_ai_provider() -> String {
    "local".to_string()
}
fn default_ai_model() -> String {
    "gpt-4".to_string()
}

// OCR defaults
fn default_ocr_languages() -> String {
    "por+eng".to_string()
}
fn default_ocr_timeout() -> u64 {
    5
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralConfig {
                max_history_items: default_max_history(),
                poll_interval_ms: default_poll_interval(),
                max_text_size: default_max_text_size(),
                max_image_size: default_max_image_size(),
            },
            hotkeys: HotkeyConfig {
                show_history_modifier: default_hotkey_modifier(),
                show_history_key: default_hotkey_key(),
                show_history_alt_modifier: None,
                show_history_alt_key: None,
            },
            ui: UiConfig {
                theme: default_theme(),
                language: default_language(),
                font_family: default_font_family(),
                font_size: default_font_size(),
                show_notifications: default_true(),
                colors: UiColors {
                    dark: ThemeColors {
                        background: "#1e1e1e".to_string(),
                        foreground: "#ffffff".to_string(),
                        selection: "#264f78".to_string(),
                        border: "#454545".to_string(),
                    },
                    light: ThemeColors {
                        background: "#ffffff".to_string(),
                        foreground: "#000000".to_string(),
                        selection: "#0078d4".to_string(),
                        border: "#cccccc".to_string(),
                    },
                },
                window: WindowConfig {
                    width: default_window_width(),
                    max_height: default_window_height(),
                    position: default_window_position(),
                    opacity: default_window_opacity(),
                },
            },
            search: SearchConfig {
                enable_suggestions: default_enable_suggestions(),
                max_suggestions: default_max_suggestions(),
                focus_search_modifier: default_focus_search_modifier(),
                focus_search_key: default_focus_search_key(),
            },
            features: FeaturesConfig {
                capture_text: true,
                capture_images: true,
                capture_files: false,
                sync_enabled: false,
                enable_ocr: true,
            },
            privacy: PrivacyConfig {
                ignore_sensitive_apps: true,
                ignored_apps: default_ignored_apps_list(),
                detect_secrets: true,
                clear_on_exit: false,
                auto_delete_days: 0,
                enable_image_capture: default_enable_image_capture(),
                max_image_size_mb: default_max_image_size_mb(),
            },
            history: HistoryConfig {
                store_source_title: true,
                store_html: true,
            },
            advanced: AdvancedConfig {
                log_level: default_log_level(),
                database_path: None,
                ipc_socket: None,
            },
            autocomplete: AutocompleteConfig::default(),
            ocr: OCRConfig::default(),
            vault: VaultConfig::default(),
            captura: CapturaConfig::default(),
        }
    }
}

impl Default for AutocompleteConfig {
    fn default() -> Self {
        Self {
            enabled: default_autocomplete_enabled(), // ✅ ATIVADO POR PADRÃO
            max_suggestions: default_autocomplete_max_suggestions(),
            min_chars: default_autocomplete_min_chars(),
            delay_ms: default_autocomplete_delay_ms(),
            show_in_passwords: default_false(),
            ignored_apps: default_autocomplete_ignored_apps(),
            toggle_modifier: default_autocomplete_toggle_modifier(),
            toggle_key: default_autocomplete_toggle_key(),
            ai: AutocompleteAIConfig::default(),
        }
    }
}

impl Default for AutocompleteAIConfig {
    fn default() -> Self {
        Self {
            enabled: default_false(),
            provider: default_ai_provider(),
            model: default_ai_model(),
            api_key: None,
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        let config_path = Self::config_path();

        if !config_path.exists() {
            // Create default config
            let config = Self::default();
            config.save()?;
            return Ok(config);
        }

        Self::load_from(&config_path)
    }

    /// Lê e interpreta o `config.toml` em `path`. Falha se o arquivo não existir.
    pub fn load_from(path: &Path) -> Result<Self> {
        let contents = std::fs::read_to_string(path).context("Failed to read config file")?;

        Self::parse(&contents)
    }

    /// Reads a config that may set only some keys (hand-written, or written by
    /// the Nix module): what is missing comes from the defaults.
    fn parse(contents: &str) -> Result<Self> {
        let file: toml::Value = toml::from_str(contents).context("Failed to parse config file")?;
        let mut merged =
            toml::Value::try_from(Self::default()).context("Failed to serialize defaults")?;
        merge_toml(&mut merged, file);
        merged.try_into().context("Invalid config file")
    }

    pub fn save(&self) -> Result<()> {
        let config_path = Self::config_path();

        // Create config directory if it doesn't exist
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let contents = toml::to_string_pretty(self).context("Failed to serialize config")?;

        std::fs::write(&config_path, contents).context("Failed to write config file")?;

        Ok(())
    }

    pub fn config_path() -> PathBuf {
        let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        path.push("clippit");
        path.push("config.toml");
        path
    }
}

fn merge_toml(base: &mut toml::Value, over: toml::Value) {
    match (base, over) {
        (toml::Value::Table(base), toml::Value::Table(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(slot) => merge_toml(slot, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) => *base = over,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf_paths(value: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, inner) in map {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    leaf_paths(inner, &path, out);
                }
            }
            _ => out.push(prefix.to_string()),
        }
    }

    #[test]
    fn nix_known_keys_match_the_config_fields() {
        let known: serde_json::Value =
            serde_json::from_str(include_str!("../../../nix/known-keys.json")).unwrap();
        let mut listed: Vec<String> = known["config"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap().to_string())
            .collect();
        let mut actual = Vec::new();
        leaf_paths(
            &serde_json::to_value(Config::default()).unwrap(),
            "",
            &mut actual,
        );
        listed.sort();
        actual.sort();
        assert_eq!(
            listed, actual,
            "update nix/known-keys.json and docs/configuration.md"
        );
    }

    #[test]
    fn test_partial_config_keeps_defaults() {
        let config = Config::parse("[general]\nmax_history_items = 500\n").unwrap();
        assert_eq!(config.general.max_history_items, 500);
        assert_eq!(config.general.poll_interval_ms, default_poll_interval());
        assert!(config.features.enable_ocr);
    }

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.general.max_history_items, 100);
        assert_eq!(config.hotkeys.show_history_modifier, "super");
        assert_eq!(config.hotkeys.show_history_key, "v");
        assert!(config.history.store_source_title);
        assert!(config.history.store_html);
        assert_eq!(config.vault.auto_lock_minutes, 5);
    }

    #[test]
    fn vault_legacy_toml_keeps_the_default_auto_lock() {
        let cfg = Config::parse("[general]\nmax_history_items = 10\n").unwrap();
        assert_eq!(cfg.vault.auto_lock_minutes, 5);
        let cfg = Config::parse("[vault]\nauto_lock_minutes = 0\n").unwrap();
        assert_eq!(cfg.vault.auto_lock_minutes, 0);
    }

    #[test]
    fn test_serialize_deserialize() {
        let config = Config::default();
        let toml_str = toml::to_string(&config).unwrap();
        let parsed: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.general.max_history_items, 100);
    }

    #[test]
    fn load_from_reads_existing_file() {
        let path =
            std::env::temp_dir().join(format!("clippit-config-load-from-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, "[general]\nmax_history_items = 42\n").unwrap();

        let config = Config::load_from(&path).unwrap();
        assert_eq!(config.general.max_history_items, 42);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn privacy_legacy_toml_keeps_new_defaults() {
        let cfg = Config::parse(
            "[privacy]\nignore_sensitive_apps = false\nenable_image_capture = true\n",
        )
        .unwrap();
        assert!(!cfg.privacy.ignore_sensitive_apps);
        assert!(cfg.privacy.detect_secrets);
        assert!(!cfg.privacy.clear_on_exit);
        assert_eq!(cfg.privacy.auto_delete_days, 0);
        assert!(!cfg.privacy.ignored_apps.is_empty());
    }

    #[test]
    fn load_from_errors_when_file_missing() {
        let path =
            std::env::temp_dir().join(format!("clippit-config-missing-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);

        assert!(Config::load_from(&path).is_err());
    }

    #[test]
    fn captura_has_sensible_defaults_and_old_files_keep_them() {
        let cfg = Config::parse("[general]\nmax_history_items = 10\n").unwrap();
        assert_eq!(cfg.captura.formato, "png");
        assert!(cfg.captura.fechar_ao_copiar);
        assert!(cfg.captura.ia_acoes);
        assert!(cfg.captura.pasta.is_empty());

        let cfg = Config::parse("[captura]\nformato = \"jpg\"\nia_acoes = false\n").unwrap();
        assert_eq!(cfg.captura.formato, "jpg");
        assert!(!cfg.captura.ia_acoes);
        assert!(
            cfg.captura.fechar_ao_copiar,
            "o que não foi dito segue o padrão"
        );
    }

    #[test]
    fn captura_folder_defaults_to_pictures_clippit_and_accepts_tilde() {
        let padrao = CapturaConfig::default().pasta_efetiva();
        assert!(padrao.ends_with("Clippit"), "{padrao:?}");

        let cfg = CapturaConfig {
            pasta: "/tmp/prints".into(),
            ..CapturaConfig::default()
        };
        assert_eq!(cfg.pasta_efetiva(), PathBuf::from("/tmp/prints"));

        let cfg = CapturaConfig {
            pasta: "~/Capturas".into(),
            ..CapturaConfig::default()
        };
        let esperado = dirs::home_dir().unwrap_or_default().join("Capturas");
        assert_eq!(cfg.pasta_efetiva(), esperado);
    }

    #[test]
    fn captura_format_only_accepts_png_or_jpg() {
        let com = |f: &str| CapturaConfig {
            formato: f.into(),
            ..CapturaConfig::default()
        };
        assert_eq!(com("png").formato_valido(), "png");
        assert_eq!(com("JPG").formato_valido(), "jpg");
        assert_eq!(com(" jpeg ").formato_valido(), "jpg");
        assert_eq!(com("webp").formato_valido(), "png");
        assert_eq!(com("").formato_valido(), "png");
    }
}
