use anyhow::Result;
use clippit_core::privacy::texto_parece_segredo;
use clippit_core::storage::Storage;
use std::path::Path;
use tesseract::Tesseract;
use tracing::{error, info, warn};

pub struct OCRProcessor {
    languages: String, // "por+eng"
}

impl OCRProcessor {
    pub fn new(languages: &str) -> Self {
        Self {
            languages: languages.to_string(),
        }
    }

    /// Processa OCR em imagem e retorna texto extraído
    pub fn process_image(&self, image_path: &Path) -> Result<Option<String>> {
        info!("🔍 Starting OCR for: {:?}", image_path);

        // Verificar se arquivo existe
        if !image_path.exists() {
            warn!("⚠️ Image file not found: {:?}", image_path);
            return Ok(None);
        }

        // Inicializar Tesseract
        let mut tesseract = match Tesseract::new(None, Some(&self.languages)) {
            Ok(t) => t,
            Err(e) => {
                error!("❌ Failed to initialize Tesseract: {}", e);
                return Err(e.into());
            }
        };

        // Configurar imagem
        tesseract = match tesseract.set_image(image_path.to_str().unwrap()) {
            Ok(t) => t,
            Err(e) => {
                error!("❌ Failed to set image: {}", e);
                return Err(e.into());
            }
        };

        // Extrair texto
        match tesseract.get_text() {
            Ok(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    info!("ℹ️ No text found in image");
                    Ok(None)
                } else {
                    info!("✅ OCR extracted {} characters", trimmed.len());
                    Ok(Some(trimmed.to_string()))
                }
            }
            Err(e) => {
                error!("❌ OCR failed: {}", e);
                Err(e.into())
            }
        }
    }
}

/// O texto lido de uma imagem pode ser uma chave, senha ou cartão que apareceu numa captura de tela.
/// Vale o bloco de chave privada em várias linhas ou qualquer linha que seja um segredo por inteiro.
fn ocr_parece_segredo(texto: &str) -> bool {
    texto_parece_segredo(texto) || texto.lines().any(texto_parece_segredo)
}

/// Grava o texto lido no item. Com a detecção de segredos ligada, texto que parece segredo não é gravado:
/// o item continua no histórico, só sem o texto lido (que serviria de busca, de contexto para a IA e de
/// índice semântico). Devolve `true` quando gravou.
fn gravar_ocr(db_path: &str, entry_id: i64, ocr_text: &str, detectar_segredos: bool) -> bool {
    if detectar_segredos && ocr_parece_segredo(ocr_text) {
        info!(
            "🔒 OCR text of entry {} looks like a secret; not stored",
            entry_id
        );
        return false;
    }
    // Criar conexão própria para write (WAL permite múltiplas conexões)
    match Storage::new(db_path) {
        Ok(storage) => {
            if let Err(e) = storage.update_ocr_text(entry_id, ocr_text) {
                error!("❌ Failed to update OCR text in database: {}", e);
                false
            } else {
                info!("✅ OCR text saved for entry {}", entry_id);
                true
            }
        }
        Err(e) => {
            error!("❌ Failed to open database for OCR update: {}", e);
            false
        }
    }
}

/// Processa OCR para uma entrada do histórico (função assíncrona)
pub async fn process_ocr_for_entry(
    entry_id: i64,
    image_path: String,
    languages: String,
    db_path: String,
    detectar_segredos: bool,
) {
    // Spawn blocking para não bloquear runtime async
    let result = tokio::task::spawn_blocking(move || {
        let processor = OCRProcessor::new(&languages);
        processor.process_image(Path::new(&image_path))
    })
    .await;

    match result {
        Ok(Ok(Some(ocr_text))) => {
            gravar_ocr(&db_path, entry_id, &ocr_text, detectar_segredos);
        }
        Ok(Ok(None)) => {
            info!("ℹ️ No text found in image {}", entry_id);
        }
        Ok(Err(e)) => {
            error!("❌ OCR processing error for entry {}: {}", entry_id, e);
        }
        Err(e) => {
            error!("❌ Tokio task error: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clippit_core::types::ClipboardEntry;

    /// Monta o segredo em tempo de execução: nada com cara de chave fica no código-fonte.
    fn chave_de_teste() -> String {
        format!("{}{}", "sk-", "a1B2c3D4e5F6g7H8i9J0k1L2")
    }

    /// Pasta própria no /tmp, removida ao sair do escopo (sem depender de crate de arquivo temporário).
    struct PastaTemp(std::path::PathBuf);

    impl Drop for PastaTemp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn banco_com_imagem() -> (PastaTemp, String, i64) {
        static CONTADOR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = PastaTemp(std::env::temp_dir().join(format!(
            "clippit-ocr-{}-{}",
            std::process::id(),
            n
        )));
        let _ = std::fs::remove_dir_all(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        let db = dir.0.join("history.db").to_string_lossy().into_owned();
        let storage = Storage::new(&db).unwrap();
        let id = storage
            .insert(&ClipboardEntry::new_image_with_dimensions(
                "/tmp/clippit-ocr-teste.png".to_string(),
                Some(vec![1, 2, 3]),
                10,
                10,
            ))
            .unwrap();
        (dir, db, id)
    }

    fn ocr_gravado(db: &str, id: i64) -> Option<String> {
        Storage::new(db)
            .unwrap()
            .get_by_id(id)
            .unwrap()
            .unwrap()
            .ocr_text
    }

    #[test]
    fn texto_comum_e_gravado() {
        let (_dir, db, id) = banco_com_imagem();
        assert!(gravar_ocr(&db, id, "Reunião às 15h\nSala 3", true));
        assert_eq!(
            ocr_gravado(&db, id).as_deref(),
            Some("Reunião às 15h\nSala 3")
        );
    }

    #[test]
    fn linha_que_e_um_segredo_nao_e_gravada() {
        let (_dir, db, id) = banco_com_imagem();
        let texto = format!("Sua chave de API:\n{}\nCopie e guarde", chave_de_teste());
        assert!(ocr_parece_segredo(&texto));
        assert!(!gravar_ocr(&db, id, &texto, true));
        assert_eq!(ocr_gravado(&db, id), None);
    }

    #[test]
    fn com_a_deteccao_desligada_grava_do_mesmo_jeito() {
        let (_dir, db, id) = banco_com_imagem();
        let texto = format!("Sua chave de API:\n{}", chave_de_teste());
        assert!(gravar_ocr(&db, id, &texto, false));
        assert_eq!(ocr_gravado(&db, id).as_deref(), Some(texto.as_str()));
    }

    #[test]
    fn chave_privada_em_varias_linhas_e_reconhecida() {
        let corpo = "bWlvbG8gZGUgdGVzdGU=";
        let pem = format!(
            "{}\n{}\n{}",
            ["-----BEGIN ", "PRIVATE KEY-----"].concat(),
            corpo,
            ["-----END ", "PRIVATE KEY-----"].concat()
        );
        assert!(ocr_parece_segredo(&pem));
    }

    #[test]
    fn prosa_com_a_palavra_chave_nao_e_segredo() {
        assert!(!ocr_parece_segredo(
            "A chave sk- fica no cofre\nSenha: veja o papel"
        ));
    }
}
