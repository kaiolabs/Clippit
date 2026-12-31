pub mod config;
pub mod history;
pub mod meta;
pub mod paths;
pub mod privacy;
pub mod rules;
pub mod storage;
pub mod tools;
pub mod types;
pub mod validator;
pub mod vault;

pub use config::{Config, HistoryConfig, PrivacyConfig};
pub use history::HistoryManager;
pub use meta::{ClipboardMeta, ClipboardMetaInsert};
pub use types::{ClipboardEntry, ContentType};
pub use validator::ContentValidator;

// Initialize i18n
rust_i18n::i18n!("locales", fallback = "en");

// Re-export the t! macro for use in other crates
pub use rust_i18n::t;

/// Set the application language
pub fn set_language(lang: &str) {
    rust_i18n::set_locale(lang);
}
