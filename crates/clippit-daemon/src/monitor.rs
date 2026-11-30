use anyhow::Result;
use arboard::{Clipboard, ImageData};
use clippit_core::{ClipboardEntry, Config, HistoryManager};
use image::{self, DynamicImage, ImageFormat};
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::sleep;
use tracing::{error, info, warn};

use crate::ocr_processor;

#[derive(Debug, PartialEq, Eq)]
enum TextOutcome {
    Unchanged,
    Saved(i64),
    Duplicate,
    Failed,
}

/// Processa um novo texto da área de transferência (sem depender de arboard).
fn handle_clipboard_text(
    history_manager: &Mutex<HistoryManager>,
    last_text: &mut Option<String>,
    text: String,
) -> TextOutcome {
    if last_text.as_ref() == Some(&text) {
        return TextOutcome::Unchanged;
    }

    info!("Clipboard text changed, saving to history");

    let entry = ClipboardEntry::new_text(text.clone());
    let mut manager = history_manager.lock().unwrap();
    match manager.add_entry(entry) {
        Ok(Some(id)) => {
            *last_text = Some(text);
            TextOutcome::Saved(id)
        }
        Ok(None) => {
            *last_text = Some(text);
            TextOutcome::Duplicate
        }
        Err(e) => {
            // A falha também é lembrada: sem isso o mesmo texto seria tentado de novo a cada poll (80 ms) e o
            // journal se encheria de erros. Texto inválido (vazio, grande demais) nunca passaria; numa falha de
            // armazenamento basta copiar de novo.
            error!(
                "Failed to save entry (not retried until the clipboard changes): {}",
                e
            );
            *last_text = Some(text);
            TextOutcome::Failed
        }
    }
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

    let mut last_text: Option<String> = None;
    let mut last_image_hash: Option<String> = None;
    // No GNOME o arboard lê pelo Xwayland. Se a sessão cai, o Xwayland
    // reinicia e a conexão antiga morre calada: todo get_text vira erro e
    // nada mais é gravado. Erros seguidos (fora "vazio") ou a cada 5 min:
    // abre uma conexão nova.
    let mut bad_reads: u32 = 0;
    let mut opened_at = std::time::Instant::now();

    loop {
        // Load config for each iteration (to respect runtime changes)
        let config = Config::load().unwrap_or_default();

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
        match text_read {
            Ok(text) => {
                match handle_clipboard_text(history_manager.as_ref(), &mut last_text, text) {
                    TextOutcome::Unchanged | TextOutcome::Duplicate | TextOutcome::Failed => {}
                    TextOutcome::Saved(id) => {
                        info!("Saved text entry with id {}", id);
                    }
                }
            }
            Err(_) => {
                // No text in clipboard or error reading - this is normal
            }
        }

        // Try to get image if enabled
        if config.privacy.enable_image_capture {
            match clipboard.get_image() {
                Ok(img_data) => {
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
                                            let thumbnail = create_thumbnail(&optimized, 128).ok();

                                            // Save image to file
                                            match save_image_to_file(&optimized, &current_hash) {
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
                                                    let mut manager =
                                                        history_manager.lock().unwrap();

                                                    match manager.add_entry(entry) {
                                                        Ok(Some(id)) => {
                                                            info!("✅ Saved image entry with id {} (with thumbnail)", id);
                                                            last_image_hash =
                                                                Some(current_hash.clone());

                                                            // Disparar OCR em background se habilitado
                                                            if config.features.enable_ocr {
                                                                let path_clone = image_path_for_ocr;
                                                                let languages =
                                                                    config.ocr.languages.clone();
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
                                                                    )
                                                                    .await;
                                                                });
                                                            }
                                                        }
                                                        Ok(None) => {
                                                            info!("⏭️  Image duplicate, skipped");
                                                            // Update hash even for duplicates to avoid loop
                                                            last_image_hash =
                                                                Some(current_hash.clone());
                                                        }
                                                        Err(e) => {
                                                            error!(
                                                                "❌ Failed to save image entry: {}",
                                                                e
                                                            );
                                                            last_image_hash =
                                                                Some(current_hash.clone());
                                                        }
                                                    }
                                                }
                                                Err(e) => {
                                                    error!("❌ Failed to save image file: {}", e);
                                                    last_image_hash = Some(current_hash.clone());
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            error!("❌ Failed to optimize image: {}", e);
                                            last_image_hash = Some(current_hash.clone());
                                        }
                                    }
                                } else {
                                    // CRITICAL: Update hash even for duplicates to avoid infinite loop!
                                    // Without this, daemon keeps processing same image forever
                                    // Use trace level to avoid log spam (clipboard has same image constantly)
                                    last_image_hash = Some(current_hash);
                                }
                            } else {
                                warn!(
                                    "⚠️  Image too large ({} MB > {} MB), skipping",
                                    png_bytes.len() / 1024 / 1024,
                                    config.privacy.max_image_size_mb
                                );
                            }
                        }
                        Err(e) => {
                            warn!("Failed to convert image data to PNG: {}", e);
                        }
                    }
                }
                Err(_) => {
                    // No image in clipboard - this is normal
                }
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

    std::fs::create_dir_all(&images_dir)?;

    // Create filename from hash
    let filename = format!("{}.png", hash);
    let mut file_path = images_dir.clone();
    file_path.push(&filename);

    // Save image to file
    std::fs::write(&file_path, image_data)?;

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

    #[test]
    fn new_text_saved_and_last_text_updated() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut last_text = None;

        let outcome = handle_clipboard_text(&manager, &mut last_text, "hello".to_string());
        assert_eq!(outcome, TextOutcome::Saved(1));
        assert_eq!(last_text, Some("hello".to_string()));

        let outcome = handle_clipboard_text(&manager, &mut last_text, "hello".to_string());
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

        let mut last_text = None;
        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, "already".to_string()),
            TextOutcome::Duplicate
        );
        assert_eq!(last_text, Some("already".to_string()));

        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, "already".to_string()),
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

        let mut last_text = None;
        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, "dup".to_string()),
            TextOutcome::Duplicate
        );

        let outcome = handle_clipboard_text(&manager, &mut last_text, "fresh".to_string());
        assert!(matches!(outcome, TextOutcome::Saved(_)));
    }

    #[test]
    fn invalid_text_failed_then_unchanged() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut last_text = None;

        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, String::new()),
            TextOutcome::Failed
        );
        assert_eq!(last_text, Some(String::new()));

        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, String::new()),
            TextOutcome::Unchanged
        );
    }

    /// O texto igual ao último visto (o caso de 12 em cada 12 polls) não pode nem tocar no mutex do histórico.
    /// Com o mutex envenenado, qualquer `lock().unwrap()` entraria em pânico.
    #[test]
    fn unchanged_text_never_touches_the_history_mutex() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let envenenado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = manager.lock().unwrap();
            panic!("envenenando o mutex de propósito");
        }));
        assert!(envenenado.is_err());
        assert!(manager.is_poisoned());

        let mut last_text = Some("igual".to_string());
        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, "igual".to_string()),
            TextOutcome::Unchanged
        );
    }

    #[test]
    fn sequence_a_b_a_yields_two_history_entries() {
        let manager = Mutex::new(HistoryManager::new_in_memory(100).unwrap());
        let mut last_text = None;

        handle_clipboard_text(&manager, &mut last_text, "A".to_string());
        handle_clipboard_text(&manager, &mut last_text, "B".to_string());
        assert_eq!(
            handle_clipboard_text(&manager, &mut last_text, "A".to_string()),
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
}
