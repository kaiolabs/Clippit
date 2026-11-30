use anyhow::Result;
use arboard::{Clipboard, ImageData};
use clippit_core::{ClipboardEntry, ContentValidator, HistoryManager};
use image::{self, DynamicImage, ImageFormat};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::sleep;
use tracing::{error, info, warn};

use clippit_core::privacy::{captura_pausada_ativa, FonteCopiaLeitor};

use crate::clipboard_meta::gravar_meta_entrada;
use crate::config_cache::ConfigCache;
use crate::image_seen::{fingerprint, ImageSeen};
use crate::ocr_processor;
use crate::privacy_gate::{
    aplicar_regras, registrar_ignorado_por_regra, registrar_regras, PrivacyGate,
};
use crate::retry::{RetryGate, SAVE_RETRY_DELAY};
use crate::rules_cache::RulesCache;
use crate::x11_selection::LiveSelectionTargets;

/// Abstração do histórico para permitir injetar falhas de armazenamento nos testes.
trait EntrySink {
    fn add_entry(&mut self, entry: ClipboardEntry) -> Result<Option<i64>>;
}

impl EntrySink for HistoryManager {
    fn add_entry(&mut self, entry: ClipboardEntry) -> Result<Option<i64>> {
        HistoryManager::add_entry(self, entry)
    }
}

/// Estado do último texto processado e da pausa entre novas tentativas de gravação.
#[derive(Default)]
struct TextState {
    last: Option<String>,
    /// Último texto BRUTO da área de transferência que já foi avaliado (privacidade + regras). `last` guarda o que
    /// foi para o histórico, e uma regra pode mudá-lo (aparar, limpar URL…): sem esta marca, o texto original
    /// seria avaliado de novo a cada volta do monitor enquanto continuasse copiado.
    bruto_tratado: Option<String>,
    last_files_key: Option<String>,
    retry: RetryGate<String>,
    last_no_text_probe: Option<Instant>,
}

impl TextState {
    /// O texto bruto lido da área de transferência já foi tratado (salvo, descartado ou ignorado por regra)?
    fn bruto_ja_tratado(&self, bruto: &str) -> bool {
        self.last.as_deref() == Some(bruto) || self.bruto_tratado.as_deref() == Some(bruto)
    }
}

const NO_TEXT_PROBE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
enum TextOutcome {
    Unchanged,
    Waiting,
    Saved(i64),
    Duplicate,
    Rejected,
    Failed,
}

/// Processa um novo texto da área de transferência (sem depender de arboard).
fn deve_sondar_sem_texto(state: &TextState, now: Instant) -> bool {
    match state.last_no_text_probe {
        None => true,
        Some(t) => now.duration_since(t) >= NO_TEXT_PROBE_INTERVAL,
    }
}

fn try_save_uri_list<S: EntrySink>(
    history: &Mutex<S>,
    state: &mut TextState,
    targets: &LiveSelectionTargets,
    gate: &mut PrivacyGate<'_>,
    now: Instant,
) -> Option<i64> {
    state.last_no_text_probe = Some(now);
    let files = targets.fetch_files_only();
    if files.is_empty() {
        return None;
    }
    let extras_files = files;
    let key = extras_files.join("\n");
    if state.last_files_key.as_deref() == Some(key.as_str()) {
        return None;
    }
    if gate.descartar_novo_texto(&key).is_some() {
        state.last_files_key = Some(key);
        return None;
    }
    match handle_clipboard_text(history, state, key.clone(), now) {
        TextOutcome::Saved(id) => {
            state.last_files_key = Some(key);
            Some(id)
        }
        TextOutcome::Duplicate => {
            state.last_files_key = Some(key);
            None
        }
        _ => None,
    }
}

fn handle_clipboard_text<S: EntrySink>(
    history: &Mutex<S>,
    state: &mut TextState,
    text: String,
    now: Instant,
) -> TextOutcome {
    if state.last.as_ref() == Some(&text) {
        return TextOutcome::Unchanged;
    }

    if state.retry.should_wait(&text, now) {
        return TextOutcome::Waiting;
    }

    info!("Clipboard text changed, saving to history");

    let entry = ClipboardEntry::new_text(text.clone());
    let mut manager = history.lock().unwrap();
    match manager.add_entry(entry) {
        Ok(Some(id)) => {
            state.last = Some(text);
            state.retry.clear();
            TextOutcome::Saved(id)
        }
        Ok(None) => {
            state.last = Some(text);
            state.retry.clear();
            TextOutcome::Duplicate
        }
        Err(e) => {
            if ContentValidator::validate_text(&text).is_err() {
                // Texto inválido nunca passará; não repetir a cada poll nem a cada 5 s.
                error!(
                    "Failed to save entry: text was rejected and will not be retried until the clipboard changes: {}",
                    e
                );
                state.last = Some(text);
                state.retry.clear();
                TextOutcome::Rejected
            } else {
                error!(
                    "Failed to save entry (will retry in {:?}): {}",
                    SAVE_RETRY_DELAY, e
                );
                state.retry.failed(text, now, SAVE_RETRY_DELAY);
                TextOutcome::Failed
            }
        }
    }
}

/// Grava o texto que saiu das regras e, se o caso não vai precisar de nova tentativa, marca o texto bruto como
/// tratado (ver `TextState::bruto_tratado`).
fn salvar_texto_das_regras<S: EntrySink>(
    history: &Mutex<S>,
    state: &mut TextState,
    bruto: &str,
    salvar: String,
    now: Instant,
) -> TextOutcome {
    let resultado = handle_clipboard_text(history, state, salvar, now);
    if !matches!(resultado, TextOutcome::Waiting | TextOutcome::Failed) {
        state.bruto_tratado = Some(bruto.to_string());
    }
    resultado
}

pub async fn start_monitor(history_manager: Arc<Mutex<HistoryManager>>) -> Result<()> {
    info!("Starting clipboard monitor (Wayland-native with arboard)...");

    // Retry clipboard initialization with exponential backoff
    // This is crucial for boot scenarios where Wayland may not be ready
    let mut clipboard = None;
    let mut retry_delay = Duration::from_millis(100);

    for attempt in 1..=10 {
        match Clipboard::new() {
            Ok(clip) => {
                clipboard = Some(clip);
                info!(
                    "✅ Clipboard initialized successfully on attempt {}",
                    attempt
                );
                break;
            }
            Err(e) => {
                warn!(
                    "Failed to initialize clipboard (attempt {}/10): {}. Retrying in {:?}...",
                    attempt, e, retry_delay
                );
                sleep(retry_delay).await;
                // Exponential backoff: double delay each time, max 5s
                retry_delay = std::cmp::min(retry_delay * 2, Duration::from_secs(5));
            }
        }
    }

    let mut clipboard = clipboard.ok_or_else(|| {
        anyhow::anyhow!(
            "Failed to initialize clipboard after 10 attempts. Wayland may not be ready."
        )
    })?;

    let mut text_state = TextState::default();
    let mut last_image_hash: Option<String> = None;
    let mut image_seen = ImageSeen::default();
    // No GNOME o arboard lê pelo Xwayland. Se a sessão cai, o Xwayland
    // reinicia e a conexão antiga morre calada: todo get_text vira erro e
    // nada mais é gravado. Erros seguidos (fora "vazio") ou a cada 5 min:
    // abre uma conexão nova.
    let mut bad_reads: u32 = 0;
    let mut opened_at = std::time::Instant::now();
    let mut config_cache = ConfigCache::new();
    let mut rules_cache = RulesCache::new();
    let mut fonte_leitor = FonteCopiaLeitor::default();
    let targets = LiveSelectionTargets::new();

    loop {
        // Respeita mudanças em tempo de execução com um único stat por poll.
        let config = config_cache.get();
        let rules = rules_cache.motor();

        if bad_reads >= 12 || opened_at.elapsed() >= Duration::from_secs(300) {
            if bad_reads >= 12 {
                warn!(
                    "Clipboard parou de responder ({} erros seguidos): reconectando",
                    bad_reads
                );
            }
            match Clipboard::new() {
                Ok(clip) => clipboard = clip,
                Err(e) => warn!("Não consegui reconectar a área de transferência: {}", e),
            }
            bad_reads = 0;
            opened_at = std::time::Instant::now();
        }

        // Try to get text first
        let text_read = clipboard.get_text();
        match &text_read {
            Ok(_)
            | Err(arboard::Error::ContentNotAvailable)
            | Err(arboard::Error::ConversionFailure) => bad_reads = 0,
            Err(_) => bad_reads += 1,
        }
        fonte_leitor.nova_rodada();
        targets.invalidate_round();
        let pausado = captura_pausada_ativa();
        let mut clipboard_tem_imagem = false;

        match text_read {
            Ok(ref text) => {
                let now = Instant::now();
                if text.is_empty() {
                    // Lista de arquivos sem texto: sondagem limitada no fim do ciclo.
                } else if !text_state.bruto_ja_tratado(text) {
                    if pausado {
                        text_state.last = Some(text.clone());
                    } else {
                        let mut gate = PrivacyGate {
                            config: &config.privacy,
                            fonte: &mut fonte_leitor,
                            targets: &targets,
                        };
                        if let Some(motivo) = gate.descartar_novo_texto(text) {
                            crate::privacy_gate::PrivacyGate::registrar_descarte(motivo);
                            text_state.last = Some(text.clone());
                        } else {
                            let ev = fonte_leitor.ler_recente();
                            let app_id = ev.as_ref().map(|e| e.app_id.as_str()).unwrap_or("");
                            let wm_class = ev.as_ref().map(|e| e.wm_class.as_str()).unwrap_or("");
                            let reg = aplicar_regras(rules, text, app_id, wm_class);
                            if reg.ignorar {
                                registrar_ignorado_por_regra(&reg.nomes);
                                text_state.last = Some(text.clone());
                            } else {
                                let salvar = reg.texto;
                                match salvar_texto_das_regras(
                                    history_manager.as_ref(),
                                    &mut text_state,
                                    text,
                                    salvar.clone(),
                                    now,
                                ) {
                                    TextOutcome::Unchanged
                                    | TextOutcome::Waiting
                                    | TextOutcome::Duplicate
                                    | TextOutcome::Rejected
                                    | TextOutcome::Failed => {}
                                    TextOutcome::Saved(id) => {
                                        info!("Saved text entry with id {}", id);
                                        registrar_regras(&reg.nomes);
                                        text_state.last_files_key = None;
                                        if reg.fixar {
                                            let ts =
                                                chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.6fZ");
                                            if let Err(e) =
                                                clippit_core::privacy::fixar_texto_do_historico(
                                                    id,
                                                    &salvar,
                                                    &ts.to_string(),
                                                )
                                            {
                                                warn!("Não consegui fixar pelo histórico: {e}");
                                            }
                                        }
                                        gravar_meta_entrada(
                                            history_manager.as_ref(),
                                            id,
                                            &mut fonte_leitor,
                                            &targets,
                                            &config.history,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Err(arboard::Error::ContentNotAvailable) => {
                // Lista de arquivos sem texto: sondagem limitada no fim do ciclo.
            }
            Err(_) => {
                // Outro erro na leitura de texto — normal em imagem/arquivo puro
            }
        }

        // Try to get image if enabled
        image_seen.settings_changed(
            config.privacy.enable_image_capture,
            config.privacy.max_image_size_mb,
        );
        if config.privacy.enable_image_capture {
            let now = std::time::Instant::now();
            let image = clipboard.get_image().ok().and_then(|img_data| {
                clipboard_tem_imagem = true;
                let fp = fingerprint(&img_data);
                (!image_seen.should_skip(&fp, now)).then_some((img_data, fp))
            });
            match image {
                Some((img_data, fp)) => {
                    let mut gate = PrivacyGate {
                        config: &config.privacy,
                        fonte: &mut fonte_leitor,
                        targets: &targets,
                    };
                    if pausado {
                        // Captura pausada: a imagem não entra, e também não entra depois da retomada.
                        image_seen.remember(fp);
                    } else if let Some(motivo) = gate.descartar_nova_imagem() {
                        crate::privacy_gate::PrivacyGate::registrar_descarte(motivo);
                        image_seen.remember(fp);
                    } else {
                        // Convert arboard::ImageData to Vec<u8> (PNG format)
                        match convert_image_data_to_png(&img_data) {
                            Ok(png_bytes) => {
                                // Validate size (convert MB to bytes)
                                let max_size_bytes =
                                    (config.privacy.max_image_size_mb as usize) * 1024 * 1024;

                                if png_bytes.len() <= max_size_bytes {
                                    // Compute hash to avoid duplicates
                                    use sha2::{Digest, Sha256};
                                    let mut hasher = Sha256::new();
                                    hasher.update(&png_bytes);
                                    let current_hash = format!("{:x}", hasher.finalize());

                                    // Only save if different from last image
                                    if last_image_hash.as_ref() != Some(&current_hash) {
                                        info!(
                                        "📸 New image detected (PNG: {} bytes, hash: {}...), optimizing...",
                                        png_bytes.len(),
                                        &current_hash[..12]
                                    );

                                        // Optimize if needed (max 2048px)
                                        match optimize_image(png_bytes.clone(), 2048) {
                                            Ok((optimized, width, height)) => {
                                                // Generate thumbnail (128x128)
                                                let thumbnail =
                                                    create_thumbnail(&optimized, 128).ok();

                                                // Save image to file
                                                match save_image_to_file(&optimized, &current_hash)
                                                {
                                                    Ok(image_path) => {
                                                        info!(
                                                            "💾 Saved image to: {} ({}x{})",
                                                            image_path, width, height
                                                        );

                                                        // Clone image_path antes de mover para entry
                                                        let image_path_for_ocr = image_path.clone();

                                                        let entry =
                                                        ClipboardEntry::new_image_with_dimensions(
                                                            image_path, thumbnail, width, height,
                                                        );
                                                        // O cadeado do histórico vale só para gravar a
                                                        // entrada: a leitura X11 dos metadados (abaixo) pode
                                                        // demorar e o IPC usa o mesmo cadeado.
                                                        let salvou = history_manager
                                                            .lock()
                                                            .unwrap()
                                                            .add_entry(entry);

                                                        match salvou {
                                                            Ok(Some(id)) => {
                                                                info!("✅ Saved image entry with id {} (with thumbnail)", id);
                                                                last_image_hash =
                                                                    Some(current_hash.clone());
                                                                image_seen.remember(fp);
                                                                gravar_meta_entrada(
                                                                    history_manager.as_ref(),
                                                                    id,
                                                                    &mut fonte_leitor,
                                                                    &targets,
                                                                    &config.history,
                                                                );

                                                                // Disparar OCR em background se habilitado
                                                                if config.features.enable_ocr {
                                                                    let path_clone =
                                                                        image_path_for_ocr;
                                                                    let languages = config
                                                                        .ocr
                                                                        .languages
                                                                        .clone();
                                                                    let detectar_segredos = config
                                                                        .privacy
                                                                        .detect_secrets;
                                                                    let db_path = dirs::data_local_dir(
                                                                )
                                                                .expect(
                                                                    "Failed to get data directory",
                                                                )
                                                                .join("clippit")
                                                                .join("history.db")
                                                                .to_str()
                                                                .expect("Path to string failed")
                                                                .to_string();

                                                                    info!("🔍 Starting OCR processing in background for entry {}", id);

                                                                    tokio::spawn(async move {
                                                                        ocr_processor::process_ocr_for_entry(
                                                                        id,
                                                                        path_clone,
                                                                        languages,
                                                                        db_path,
                                                                        detectar_segredos,
                                                                    )
                                                                    .await;
                                                                    });
                                                                }
                                                            }
                                                            Ok(None) => {
                                                                info!(
                                                                    "⏭️  Image duplicate, skipped"
                                                                );
                                                                // Update hash even for duplicates to avoid loop
                                                                last_image_hash =
                                                                    Some(current_hash.clone());
                                                                image_seen.remember(fp);
                                                            }
                                                            Err(e) => {
                                                                error!(
                                                                "❌ Failed to save image entry: {}",
                                                                e
                                                            );
                                                                image_seen.storage_failed(fp, now);
                                                            }
                                                        }
                                                    }
                                                    Err(e) => {
                                                        error!(
                                                            "❌ Failed to save image file: {}",
                                                            e
                                                        );
                                                        image_seen.storage_failed(fp, now);
                                                    }
                                                }
                                            }
                                            Err(e) => {
                                                error!("❌ Failed to optimize image: {}", e);
                                                image_seen.remember(fp);
                                            }
                                        }
                                    } else {
                                        // Mesmo PNG do último: a impressão digital bruta evita reprocessar depois.
                                        last_image_hash = Some(current_hash);
                                        image_seen.remember(fp);
                                    }
                                } else {
                                    warn!(
                                        "⚠️  Image too large ({} MB > {} MB), skipping",
                                        png_bytes.len() / 1024 / 1024,
                                        config.privacy.max_image_size_mb
                                    );
                                    image_seen.remember(fp);
                                }
                            }
                            Err(e) => {
                                warn!("Failed to convert image data to PNG: {}", e);
                                image_seen.remember(fp);
                            }
                        }
                    }
                }
                None => {
                    // Sem imagem, ou a mesma de antes (ou em pausa de nova tentativa): nada a fazer
                }
            }
        }

        let sem_texto_util = matches!(&text_read, Ok(t) if t.is_empty())
            || matches!(&text_read, Err(arboard::Error::ContentNotAvailable));
        if !pausado
            && sem_texto_util
            && !clipboard_tem_imagem
            && deve_sondar_sem_texto(&text_state, Instant::now())
        {
            let now = Instant::now();
            let mut gate = PrivacyGate {
                config: &config.privacy,
                fonte: &mut fonte_leitor,
                targets: &targets,
            };
            if let Some(id) = try_save_uri_list(
                history_manager.as_ref(),
                &mut text_state,
                &targets,
                &mut gate,
                now,
            ) {
                info!("Saved file list entry with id {}", id);
                gravar_meta_entrada(
                    history_manager.as_ref(),
                    id,
                    &mut fonte_leitor,
                    &targets,
                    &config.history,
                );
            }
        }

        // Polling interval (80ms for good responsiveness)
        sleep(Duration::from_millis(80)).await;
    }
}

/// Convert arboard ImageData to PNG bytes
fn convert_image_data_to_png(img_data: &ImageData) -> Result<Vec<u8>> {
    // Create image from raw RGBA data
    let img = image::RgbaImage::from_raw(
        img_data.width as u32,
        img_data.height as u32,
        img_data.bytes.to_vec(),
    )
    .ok_or_else(|| anyhow::anyhow!("Failed to create image from raw data"))?;

    let dynamic_img = DynamicImage::ImageRgba8(img);

    // Encode to PNG
    let mut buf = Vec::new();
    dynamic_img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)?;

    // Reduced to trace to avoid log spam (runs every 80ms)
    Ok(buf)
}

fn optimize_image(data: Vec<u8>, max_dimension: u32) -> Result<(Vec<u8>, u32, u32)> {
    // Validate minimum size (avoid processing garbage data)
    if data.len() < 100 {
        return Err(anyhow::anyhow!(
            "Image data too small ({} bytes), likely invalid",
            data.len()
        ));
    }

    // Try to load image with better error messages
    let img = match image::load_from_memory(&data) {
        Ok(img) => img,
        Err(e) => {
            // Log the error type for debugging
            warn!("⚠️ Failed to load image from {} bytes: {}", data.len(), e);
            return Err(anyhow::anyhow!("Invalid image format: {}", e));
        }
    };

    let original_width = img.width();
    let original_height = img.height();
    let needs_resize = original_width > max_dimension || original_height > max_dimension;

    if needs_resize {
        info!(
            "🔧 Optimizing image from {}x{} to max {}px",
            original_width, original_height, max_dimension
        );
        let resized = img.resize(
            max_dimension,
            max_dimension,
            image::imageops::FilterType::Lanczos3,
        );
        let final_width = resized.width();
        let final_height = resized.height();
        let mut buf = Vec::new();
        resized.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)?;
        info!(
            "✅ Image optimized: {} bytes -> {} bytes",
            data.len(),
            buf.len()
        );
        Ok((buf, final_width, final_height))
    } else {
        info!(
            "✅ Image already optimal ({}x{})",
            original_width, original_height
        );
        Ok((data, original_width, original_height))
    }
}

/// Create a thumbnail (128x128) for preview purposes
fn create_thumbnail(data: &[u8], size: u32) -> Result<Vec<u8>> {
    if data.len() < 100 {
        return Err(anyhow::anyhow!("Image data too small"));
    }

    let img = image::load_from_memory(data)?;
    let thumbnail = img.resize(size, size, image::imageops::FilterType::Lanczos3);

    let mut buf = Vec::new();
    thumbnail.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)?;

    Ok(buf)
}

/// Save image to disk and return the file path
fn save_image_to_file(image_data: &[u8], hash: &str) -> Result<String> {
    // Create images directory if it doesn't exist
    let mut images_dir =
        dirs::data_local_dir().ok_or_else(|| anyhow::anyhow!("Failed to get data directory"))?;
    images_dir.push("clippit");
    images_dir.push("images");

    clippit_core::privacy::criar_pasta_privada(&images_dir)?;

    // Create filename from hash
    let filename = format!("{}.png", hash);
    let mut file_path = images_dir.clone();
    file_path.push(&filename);

    // Save image to file (só o dono lê: a imagem é uma cópia do que a pessoa viu na tela)
    clippit_core::privacy::escrever_arquivo_privado(&file_path, image_data)?;

    // Return absolute path as string
    Ok(file_path.to_string_lossy().to_string())
}

/// Set clipboard content (used for copying entries back to clipboard)
#[allow(dead_code)]
pub fn set_clipboard_content(entry: &ClipboardEntry) -> Result<()> {
    let mut clipboard = Clipboard::new()?;

    match entry.content_type {
        clippit_core::ContentType::Text => {
            if let Some(text) = &entry.content_text {
                clipboard.set_text(text)?;
                info!("✅ Set clipboard to text entry");
            }
        }
        clippit_core::ContentType::Image => {
            if let Some(data) = &entry.content_data {
                info!("📋 Setting clipboard to image ({} bytes)", data.len());

                // Load image and convert to ImageData
                let img = image::load_from_memory(data)?;
                let rgba = img.to_rgba8();

                let img_data = ImageData {
                    width: rgba.width() as usize,
                    height: rgba.height() as usize,
                    bytes: rgba.as_raw().into(),
                };

                clipboard.set_image(img_data)?;
                info!("✅ Image copied to clipboard successfully");
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retry::SAVE_RETRY_DELAY;
    use std::collections::VecDeque;

    struct ScriptedSink {
        results: VecDeque<Result<Option<i64>>>,
        call_count: usize,
    }

    impl ScriptedSink {
        fn new(results: impl IntoIterator<Item = Result<Option<i64>>>) -> Self {
            Self {
                results: results.into_iter().collect(),
                call_count: 0,
            }
        }
    }

    impl EntrySink for ScriptedSink {
        fn add_entry(&mut self, _entry: ClipboardEntry) -> Result<Option<i64>> {
            self.call_count += 1;
            self.results
                .pop_front()
                .unwrap_or_else(|| Ok(Some(self.call_count as i64)))
        }
    }

    #[test]
    fn new_text_saved_and_last_text_updated() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut state = TextState::default();
        let t0 = Instant::now();

        let outcome = handle_clipboard_text(&manager, &mut state, "hello".to_string(), t0);
        assert_eq!(outcome, TextOutcome::Saved(1));
        assert_eq!(state.last, Some("hello".to_string()));

        let outcome = handle_clipboard_text(&manager, &mut state, "hello".to_string(), t0);
        assert_eq!(outcome, TextOutcome::Unchanged);
    }

    #[test]
    fn duplicate_in_history_updates_last_text_regression() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        manager
            .lock()
            .unwrap()
            .add_entry(ClipboardEntry::new_text("already".to_string()))
            .unwrap();

        let mut state = TextState::default();
        let t0 = Instant::now();
        assert_eq!(
            handle_clipboard_text(&manager, &mut state, "already".to_string(), t0),
            TextOutcome::Duplicate
        );
        assert_eq!(state.last, Some("already".to_string()));

        assert_eq!(
            handle_clipboard_text(&manager, &mut state, "already".to_string(), t0),
            TextOutcome::Unchanged
        );
    }

    #[test]
    fn after_duplicate_new_text_still_saved() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        manager
            .lock()
            .unwrap()
            .add_entry(ClipboardEntry::new_text("dup".to_string()))
            .unwrap();

        let mut state = TextState::default();
        let t0 = Instant::now();
        assert_eq!(
            handle_clipboard_text(&manager, &mut state, "dup".to_string(), t0),
            TextOutcome::Duplicate
        );

        let outcome = handle_clipboard_text(&manager, &mut state, "fresh".to_string(), t0);
        assert!(matches!(outcome, TextOutcome::Saved(_)));
    }

    #[test]
    fn rejected_text_then_unchanged() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut state = TextState::default();
        let t0 = Instant::now();

        assert_eq!(
            handle_clipboard_text(&manager, &mut state, String::new(), t0),
            TextOutcome::Rejected
        );
        assert_eq!(state.last, Some(String::new()));

        assert_eq!(
            handle_clipboard_text(
                &manager,
                &mut state,
                String::new(),
                t0 + Duration::from_secs(3600)
            ),
            TextOutcome::Unchanged
        );
    }

    /// Texto igual ao último visto, ou em espera pelo retry, não pode tocar no mutex do histórico.
    /// Com o mutex envenenado, qualquer `lock().unwrap()` entraria em pânico.
    #[test]
    fn unchanged_and_waiting_never_touch_the_history_mutex() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let envenenado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = manager.lock().unwrap();
            panic!("envenenando o mutex de propósito");
        }));
        assert!(envenenado.is_err());
        assert!(manager.is_poisoned());

        let mut state = TextState {
            last: Some("igual".to_string()),
            ..TextState::default()
        };
        let t0 = Instant::now();
        assert_eq!(
            handle_clipboard_text(&manager, &mut state, "igual".to_string(), t0),
            TextOutcome::Unchanged
        );

        let mut waiting_state = TextState::default();
        waiting_state
            .retry
            .failed("falhou".to_string(), t0, SAVE_RETRY_DELAY);
        assert_eq!(
            handle_clipboard_text(
                &manager,
                &mut waiting_state,
                "falhou".to_string(),
                t0 + Duration::from_secs(1)
            ),
            TextOutcome::Waiting
        );
    }

    /// Uma regra que mexe no texto (aparar, limpar URL…) faz o texto salvo diferir do que está copiado. O texto
    /// original não pode voltar a ser avaliado a cada volta do monitor só por ser diferente de `last`.
    #[test]
    fn texto_reescrito_por_regra_nao_e_reavaliado() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut state = TextState::default();
        let t0 = Instant::now();
        let bruto = "  https://a.com/?id=1&utm_source=x  ";
        let salvo = "https://a.com/?id=1".to_string();

        assert!(!state.bruto_ja_tratado(bruto));
        let outcome = salvar_texto_das_regras(&manager, &mut state, bruto, salvo.clone(), t0);
        assert!(matches!(outcome, TextOutcome::Saved(_)));
        assert_eq!(state.last, Some(salvo));
        // a próxima volta vê o mesmo texto bruto na área de transferência e o pula
        assert!(state.bruto_ja_tratado(bruto));
        // copiar outra coisa volta a ser avaliado
        assert!(!state.bruto_ja_tratado("outra coisa"));
    }

    #[test]
    fn falha_ao_gravar_nao_marca_o_bruto_como_tratado() {
        let sink = Mutex::new(ScriptedSink::new([Err(anyhow::anyhow!("disco cheio"))]));
        let mut state = TextState::default();
        let t0 = Instant::now();

        let outcome = salvar_texto_das_regras(&sink, &mut state, "  oi  ", "oi".to_string(), t0);
        assert_eq!(outcome, TextOutcome::Failed);
        // falhou por motivo passageiro: tem que tentar de novo, não dar o texto por tratado
        assert!(!state.bruto_ja_tratado("  oi  "));
    }

    #[test]
    fn bruto_igual_ao_ultimo_salvo_conta_como_tratado() {
        let state = TextState {
            last: Some("igual".to_string()),
            ..TextState::default()
        };
        assert!(state.bruto_ja_tratado("igual"));
        assert!(!state.bruto_ja_tratado("diferente"));
    }

    #[test]
    fn sequence_a_b_a_yields_two_history_entries() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut state = TextState::default();
        let t0 = Instant::now();

        handle_clipboard_text(&manager, &mut state, "A".to_string(), t0);
        handle_clipboard_text(&manager, &mut state, "B".to_string(), t0);
        assert_eq!(
            handle_clipboard_text(&manager, &mut state, "A".to_string(), t0),
            TextOutcome::Duplicate
        );

        let recent = manager.lock().unwrap().get_recent(10).unwrap();
        assert_eq!(recent.len(), 2);
        let texts: Vec<_> = recent
            .iter()
            .filter_map(|e| e.content_text.as_deref())
            .collect();
        assert!(texts.contains(&"A"));
        assert!(texts.contains(&"B"));
    }

    #[test]
    fn storage_failure_waits_five_seconds_before_retry() {
        let sink = Mutex::new(ScriptedSink::new([
            Err(anyhow::anyhow!("disk full")),
            Ok(Some(7)),
        ]));
        let mut state = TextState::default();
        let t0 = Instant::now();
        let text = "persist-me".to_string();

        assert_eq!(
            handle_clipboard_text(&sink, &mut state, text.clone(), t0),
            TextOutcome::Failed
        );
        assert_eq!(state.last, None);
        assert_eq!(sink.lock().unwrap().call_count, 1);

        assert_eq!(
            handle_clipboard_text(&sink, &mut state, text.clone(), t0 + Duration::from_secs(1)),
            TextOutcome::Waiting
        );
        assert_eq!(sink.lock().unwrap().call_count, 1);

        assert_eq!(
            handle_clipboard_text(&sink, &mut state, text.clone(), t0 + SAVE_RETRY_DELAY),
            TextOutcome::Saved(7)
        );
        assert_eq!(state.last, Some(text.clone()));
        assert_eq!(sink.lock().unwrap().call_count, 2);

        assert_eq!(
            handle_clipboard_text(&sink, &mut state, text, t0 + SAVE_RETRY_DELAY),
            TextOutcome::Unchanged
        );
        assert_eq!(sink.lock().unwrap().call_count, 2);
    }

    #[test]
    fn different_text_after_storage_failure_clears_retry_gate() {
        let sink = Mutex::new(ScriptedSink::new([
            Err(anyhow::anyhow!("disk full")),
            Ok(Some(2)),
        ]));
        let mut state = TextState::default();
        let t0 = Instant::now();

        assert_eq!(
            handle_clipboard_text(&sink, &mut state, "old".to_string(), t0),
            TextOutcome::Failed
        );
        assert_eq!(
            handle_clipboard_text(
                &sink,
                &mut state,
                "new".to_string(),
                t0 + Duration::from_secs(1)
            ),
            TextOutcome::Saved(2)
        );
        assert_eq!(state.last, Some("new".to_string()));

        assert_eq!(
            handle_clipboard_text(
                &sink,
                &mut state,
                "old".to_string(),
                t0 + Duration::from_secs(1)
            ),
            TextOutcome::Saved(3)
        );
        assert_eq!(sink.lock().unwrap().call_count, 3);
    }

    #[test]
    fn second_storage_failure_restarts_retry_delay() {
        let sink = Mutex::new(ScriptedSink::new([
            Err(anyhow::anyhow!("disk full")),
            Err(anyhow::anyhow!("still full")),
            Ok(Some(9)),
        ]));
        let mut state = TextState::default();
        let t0 = Instant::now();
        let text = "retry-twice".to_string();

        assert_eq!(
            handle_clipboard_text(&sink, &mut state, text.clone(), t0),
            TextOutcome::Failed
        );

        let t_second_fail = t0 + SAVE_RETRY_DELAY;
        assert_eq!(
            handle_clipboard_text(&sink, &mut state, text.clone(), t_second_fail),
            TextOutcome::Failed
        );
        assert_eq!(sink.lock().unwrap().call_count, 2);

        assert_eq!(
            handle_clipboard_text(
                &sink,
                &mut state,
                text.clone(),
                t_second_fail + Duration::from_secs(4)
            ),
            TextOutcome::Waiting
        );

        assert_eq!(
            handle_clipboard_text(
                &sink,
                &mut state,
                text.clone(),
                t_second_fail + SAVE_RETRY_DELAY
            ),
            TextOutcome::Saved(9)
        );
        assert_eq!(sink.lock().unwrap().call_count, 3);
    }
}
