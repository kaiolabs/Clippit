//! Entrada do cliente nativo: os filtros do daemon continuam sendo a fronteira de persistência.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use clippit_core::privacy::{
    criar_pasta_privada, fixar_texto_do_historico, texto_parece_segredo, FonteCopia,
    FonteCopiaLeitor,
};
use clippit_core::rules::MotorRegras;
use clippit_core::{ClipboardEntry, ClipboardMetaInsert, Config, ContentValidator, HistoryManager};
use clippit_ipc::protocol::ClipboardCapture;
use clippit_ipc::IpcResponse;
use image::ImageFormat;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing::warn;

use crate::config_cache::ConfigCache;
use crate::privacy_gate::{
    aplicar_regras, registrar_ignorado_por_regra, registrar_regras, MotivoDescarte, PrivacyGate,
    SelectionTargetsProbe,
};
use crate::rules_cache::RulesCache;

pub const MAX_TEXT_BYTES: usize = 256 * 1024;
pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;

pub struct CaptureService {
    history: Arc<Mutex<HistoryManager>>,
    config: ConfigCache,
    rules: RulesCache,
    images: PathBuf,
}

impl CaptureService {
    pub fn new(history: Arc<Mutex<HistoryManager>>, images: PathBuf) -> Self {
        Self {
            history,
            config: ConfigCache::new(),
            rules: RulesCache::new(),
            images,
        }
    }

    pub fn options(&mut self) -> IpcResponse {
        let cfg = self.config.get();
        IpcResponse::CaptureOptions {
            max_text_bytes: MAX_TEXT_BYTES,
            max_image_bytes: image_limit(cfg),
            capture_images: cfg.privacy.enable_image_capture,
            ignored_apps: if cfg.privacy.ignore_sensitive_apps {
                cfg.privacy.ignored_apps.clone()
            } else {
                vec![]
            },
        }
    }

    pub fn capture(&mut self, snapshot: ClipboardCapture) -> IpcResponse {
        let cfg = self.config.get().clone();
        let rules = self.rules.motor();
        let Ok(mut history) = self.history.lock() else {
            return IpcResponse::Error {
                message: "Histórico indisponível.".into(),
            };
        };
        match persist(&mut history, &cfg, rules, &self.images, snapshot) {
            Ok(response) => response,
            // Mensagens de bibliotecas podem repetir partes do payload; não as devolvemos nem registramos.
            Err(_) => IpcResponse::Error {
                message: "Cópia inválida ou falha ao gravar histórico.".into(),
            },
        }
    }
}

fn image_limit(cfg: &Config) -> usize {
    (u64::from(cfg.privacy.max_image_size_mb) * 1024 * 1024).min(MAX_IMAGE_BYTES as u64) as usize
}

fn outcome(status: &str, id: Option<i64>) -> IpcResponse {
    IpcResponse::CaptureResult {
        id,
        status: status.into(),
    }
}

struct Hints;
impl SelectionTargetsProbe for Hints {
    fn clipboard_has_password_hint(&self) -> bool {
        false
    }
}

fn persist(
    history: &mut HistoryManager,
    cfg: &Config,
    rules: &MotorRegras,
    images: &Path,
    snapshot: ClipboardCapture,
) -> Result<IpcResponse> {
    // Marca explícita de segredo ou cópia própria nunca é uma preferência que se pode desligar.
    if snapshot.sensitive || snapshot.own || snapshot.source_app == "com.clippit.macos" {
        return Ok(outcome("ignored", None));
    }
    if snapshot.source_app.len() > 256 || (snapshot.text.is_none() && snapshot.image_png.is_none())
    {
        return Err(anyhow!("invalid snapshot"));
    }
    let text = snapshot.text.as_ref().map(|s| s.expose());
    if text.is_some_and(|s| s.len() > MAX_TEXT_BYTES) {
        return Err(anyhow!("text too large"));
    }
    let mut source = FonteCopiaLeitor::com_evento(Some(FonteCopia {
        seq: 0,
        sessao: "native".into(),
        ts_ms: 0,
        tipos: vec![],
        sensivel: false,
        app_id: snapshot.source_app.clone(),
        wm_class: String::new(),
        titulo: String::new(),
        proprio: false,
        segredo: false,
    }));
    let mut gate = PrivacyGate {
        config: &cfg.privacy,
        fonte: &mut source,
        targets: &Hints,
    };
    let rejected = match text {
        Some(text) => gate.descartar_novo_texto(text).or_else(|| {
            (cfg.privacy.detect_secrets && text.lines().any(texto_parece_segredo))
                .then_some(MotivoDescarte::SegredoNoTexto)
        }),
        None => gate.descartar_nova_imagem(),
    };
    if let Some(reason) = rejected {
        PrivacyGate::registrar_descarte(reason);
        return Ok(outcome("ignored", None));
    }

    let rule_result = text.map(|text| aplicar_regras(rules, text, &snapshot.source_app, ""));
    if let Some(rule) = rule_result.as_ref().filter(|rule| rule.ignorar) {
        registrar_ignorado_por_regra(&rule.nomes);
        return Ok(outcome("ignored", None));
    }
    let mut new_image = None;
    let entry = if let Some(png) = snapshot.image_png.as_ref() {
        if !cfg.privacy.enable_image_capture || image_limit(cfg) == 0 {
            return Ok(outcome("ignored", None));
        }
        let limit = image_limit(cfg);
        if png.len() > limit.div_ceil(3) * 4 {
            return Err(anyhow!("image too large"));
        }
        let bytes = STANDARD.decode(png.expose())?;
        if bytes.len() > limit {
            return Err(anyhow!("image too large"));
        }
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let prefix = format!("{hash}-");
        if history.get_recent(10)?.iter().any(|e| {
            e.image_path.as_ref().is_some_and(|p| {
                Path::new(p)
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
            })
        }) {
            return Ok(outcome("duplicate", None));
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode()?;
        let mut thumbnail = Cursor::new(Vec::new());
        image
            .thumbnail(128, 128)
            .write_to(&mut thumbnail, ImageFormat::Png)?;
        criar_pasta_privada(images)?;
        // Arquivos únicos: excluir uma entrada nunca remove a imagem de outra entrada mais antiga.
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let path = images.join(format!("{hash}-{nonce}.png"));
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                let _ = std::fs::remove_file(&path);
                return Err(error.into());
            }
        }
        let entry = ClipboardEntry::new_image_with_dimensions(
            path.to_string_lossy().into_owned(),
            Some(thumbnail.into_inner()),
            image.width(),
            image.height(),
        );
        new_image = Some(path);
        entry
    } else {
        let text = &rule_result
            .as_ref()
            .ok_or_else(|| anyhow!("missing text"))?
            .texto;
        ContentValidator::validate_text(text)?;
        if cfg.privacy.detect_secrets
            && (texto_parece_segredo(text) || text.lines().any(texto_parece_segredo))
        {
            return Ok(outcome("ignored", None));
        }
        ClipboardEntry::new_text(text.clone())
    };
    let result = history.add_entry(entry);
    if !matches!(result, Ok(Some(_))) {
        if let Some(path) = new_image.as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
    let Some(id) = result? else {
        return Ok(outcome("duplicate", None));
    };
    let meta = ClipboardMetaInsert {
        source_app_id: (!snapshot.source_app.is_empty()).then_some(snapshot.source_app),
        formats: vec![if new_image.is_some() {
            "public.png"
        } else {
            "public.utf8-plain-text"
        }
        .into()],
        ..Default::default()
    };
    if history.insert_meta(id, &meta).is_err() {
        warn!("Não consegui gravar contexto da cópia");
    }
    if let Some(rule) = rule_result {
        registrar_regras(&rule.nomes);
        if new_image.is_none() && rule.fixar {
            let ts = chrono::Utc::now().to_rfc3339();
            if fixar_texto_do_historico(id, &rule.texto, &ts).is_err() {
                warn!("Não consegui fixar cópia pela regra");
            }
        }
    }
    Ok(outcome("saved", Some(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clippit_ipc::Secret;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct World {
        history: HistoryManager,
        config: Config,
        images: PathBuf,
    }
    impl World {
        fn new() -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            Self {
                history: HistoryManager::new_in_memory(100).unwrap(),
                config: Config::default(),
                images: std::env::temp_dir().join(format!(
                    "clippit-ingest-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::SeqCst)
                )),
            }
        }
        fn capture(&mut self, snapshot: ClipboardCapture) -> IpcResponse {
            persist(
                &mut self.history,
                &self.config,
                &MotorRegras::vazio(),
                &self.images,
                snapshot,
            )
            .unwrap()
        }
    }
    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.images);
        }
    }
    fn text(value: &str) -> ClipboardCapture {
        ClipboardCapture {
            text: Some(Secret::new(value)),
            image_png: None,
            source_app: "com.example.Editor".into(),
            sensitive: false,
            own: false,
        }
    }
    fn image() -> ClipboardCapture {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut data, ImageFormat::Png)
            .unwrap();
        ClipboardCapture {
            text: None,
            image_png: Some(Secret::new(STANDARD.encode(data.into_inner()))),
            ..text("")
        }
    }
    #[test]
    fn saves_text_context_and_skips_duplicate() {
        let mut w = World::new();
        assert!(matches!(
            w.capture(text("Olá, macOS")),
            IpcResponse::CaptureResult { id: Some(_), .. }
        ));
        assert!(
            matches!(w.capture(text("Olá, macOS")), IpcResponse::CaptureResult { status, .. } if status == "duplicate")
        );
        assert_eq!(w.history.count().unwrap(), 1);
        let entry = w.history.get_recent(1).unwrap().remove(0);
        assert_eq!(
            w.history
                .get_meta(entry.id)
                .unwrap()
                .unwrap()
                .source_app_id
                .as_deref(),
            Some("com.example.Editor")
        );
    }
    #[test]
    fn never_saves_marked_content_even_when_preferences_are_off() {
        let mut w = World::new();
        w.config.privacy.ignore_sensitive_apps = false;
        w.config.privacy.detect_secrets = false;
        for (sensitive, own) in [(true, false), (false, true)] {
            let mut capture = text("não guardar");
            capture.sensitive = sensitive;
            capture.own = own;
            w.capture(capture);
        }
        assert_eq!(w.history.count().unwrap(), 0);
    }
    #[test]
    fn ignores_configured_apps_and_embedded_secret_lines() {
        let mut w = World::new();
        w.config.privacy.ignored_apps = vec!["com.example.Editor".into()];
        w.capture(text("ignorar app"));
        w.config.privacy.ignored_apps.clear();
        w.capture(text(
            "configuração\n-----BEGIN PRIVATE KEY-----\nsegredo\n-----END PRIVATE KEY-----",
        ));
        assert_eq!(w.history.count().unwrap(), 0);
    }
    #[test]
    fn applies_existing_rules_and_rechecks_result() {
        let mut w = World::new();
        let (rules, _) = clippit_core::rules::carregar_de_string(
            "[[regra]]\nnome = 'aparar'\nfazer = ['aparar']\n",
        );
        persist(
            &mut w.history,
            &w.config,
            &rules,
            &w.images,
            text("  olá  "),
        )
        .unwrap();
        assert_eq!(
            w.history.get_recent(1).unwrap()[0].content_text.as_deref(),
            Some("olá")
        );
        let (rules, _) = clippit_core::rules::carregar_de_string(
            "[[regra]]\nnome = 'substituir'\nfazer = ['substituir']\nde = 'placeholder'\npara = 'sk-012345678901234567890123'\n"
        );
        let result = persist(
            &mut w.history,
            &w.config,
            &rules,
            &w.images,
            text("placeholder"),
        )
        .unwrap();
        assert!(matches!(result, IpcResponse::CaptureResult { status, .. } if status == "ignored"));
        assert_eq!(w.history.count().unwrap(), 1);
    }
    #[test]
    fn validates_payload_without_creating_files() {
        let mut w = World::new();
        for snapshot in [
            text(""),
            text(&"a".repeat(MAX_TEXT_BYTES + 1)),
            ClipboardCapture {
                image_png: Some(Secret::new("not base64")),
                ..text("")
            },
        ] {
            assert!(persist(
                &mut w.history,
                &w.config,
                &MotorRegras::vazio(),
                &w.images,
                snapshot
            )
            .is_err());
        }
        assert_eq!(w.history.count().unwrap(), 0);
        assert!(!w.images.exists());
    }
    #[test]
    fn stores_private_image_and_deduplicates_it() {
        use std::os::unix::fs::PermissionsExt;
        let mut w = World::new();
        w.capture(image());
        w.capture(image());
        assert_eq!(w.history.count().unwrap(), 1);
        let entry = w.history.get_recent(1).unwrap().remove(0);
        assert_eq!(entry.image_width, Some(2));
        assert!(entry.thumbnail_data.is_some());
        let path = entry.image_path.unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        w.history.delete_by_id(entry.id).unwrap();
        assert!(!Path::new(&path).exists());
    }
    #[test]
    fn image_disabled_or_sensitive_companion_does_not_reach_disk() {
        let mut w = World::new();
        w.config.privacy.enable_image_capture = false;
        w.capture(image());
        w.config.privacy.enable_image_capture = true;
        let mut snapshot = image();
        snapshot.text = Some(Secret::new(
            "-----BEGIN PRIVATE KEY-----\nsegredo\n-----END PRIVATE KEY-----",
        ));
        w.capture(snapshot);
        assert_eq!(w.history.count().unwrap(), 0);
        assert!(!w.images.exists());
    }
    #[test]
    fn rejects_invalid_png_and_excessive_dimensions_before_writing() {
        let mut w = World::new();
        let mut big = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(4097, 1)
            .write_to(&mut big, ImageFormat::Png)
            .unwrap();
        for bytes in [b"not PNG".to_vec(), big.into_inner()] {
            let snapshot = ClipboardCapture {
                text: None,
                image_png: Some(Secret::new(STANDARD.encode(bytes))),
                ..text("")
            };
            assert!(persist(
                &mut w.history,
                &w.config,
                &MotorRegras::vazio(),
                &w.images,
                snapshot
            )
            .is_err());
        }
        assert_eq!(w.history.count().unwrap(), 0);
        assert!(!w.images.exists());
    }
    #[test]
    fn deleting_old_image_does_not_break_later_copy() {
        let mut w = World::new();
        w.capture(image());
        let first = w.history.get_recent(1).unwrap().remove(0);
        for n in 0..11 {
            w.capture(text(&format!("intermediate {n}")));
        }
        w.capture(image());
        let latest = w.history.get_recent(1).unwrap().remove(0);
        assert_ne!(first.image_path, latest.image_path);
        w.history.delete_by_id(first.id).unwrap();
        assert!(Path::new(latest.image_path.as_ref().unwrap()).exists());
    }
}
