//! Impressão digital barata da imagem na área de transferência e estado de “já visto”,
//! para não reprocessar PNG/SHA-256 a cada poll.

use arboard::ImageData;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use crate::retry::{RetryGate, SAVE_RETRY_DELAY};

/// Identidade barata dos bytes brutos da imagem (antes de conversão PNG).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFingerprint {
    pub width: usize,
    pub height: usize,
    pub len: usize,
    pub hash: u64,
}

/// Calcula impressão digital a partir dos bytes RGBA brutos.
pub fn fingerprint(img: &ImageData) -> ImageFingerprint {
    let mut hasher = DefaultHasher::new();
    img.bytes.hash(&mut hasher);
    ImageFingerprint {
        width: img.width,
        height: img.height,
        len: img.bytes.len(),
        hash: hasher.finish(),
    }
}

/// Lembra a última imagem definitivamente tratada e pausas de re-tentativa de gravação.
#[derive(Debug, Default)]
pub struct ImageSeen {
    last: Option<ImageFingerprint>,
    retry: RetryGate<ImageFingerprint>,
    settings: Option<(bool, u32)>,
}

impl ImageSeen {
    /// `true` se a mesma impressão digital já foi tratada ou ainda está em pausa de re-tentativa.
    pub fn should_skip(&self, fp: &ImageFingerprint, now: Instant) -> bool {
        self.last.as_ref() == Some(fp) || self.retry.should_wait(fp, now)
    }

    /// Marca resultado definitivo (gravado, duplicado, grande demais, falha de conversão, etc.).
    pub fn remember(&mut self, fp: ImageFingerprint) {
        self.last = Some(fp);
        self.retry.clear();
    }

    /// Falha de armazenamento: nova tentativa após [`SAVE_RETRY_DELAY`]; `last` não muda.
    pub fn storage_failed(&mut self, fp: ImageFingerprint, now: Instant) {
        self.retry.failed(fp, now, SAVE_RETRY_DELAY);
    }

    /// Se `enable` / `max_mb` mudaram, esquece `last` e o gate (primeira chamada só registra).
    pub fn settings_changed(&mut self, enable: bool, max_mb: u32) {
        let new_settings = (enable, max_mb);
        if let Some(prev) = self.settings {
            if prev != new_settings {
                self.last = None;
                self.retry.clear();
            }
        }
        self.settings = Some(new_settings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arboard::ImageData;
    use std::borrow::Cow;
    use std::time::Duration;

    fn img_data(width: usize, height: usize, bytes: Vec<u8>) -> ImageData<'static> {
        ImageData {
            width,
            height,
            bytes: Cow::Owned(bytes),
        }
    }

    fn solid_rgba(width: usize, height: usize, fill: u8) -> ImageData<'static> {
        let n = width * height * 4;
        img_data(width, height, vec![fill; n])
    }

    #[test]
    fn fingerprint_equal_for_identical_data() {
        let a = solid_rgba(4, 4, 0xAB);
        let b = solid_rgba(4, 4, 0xAB);
        assert_eq!(fingerprint(&a), fingerprint(&b));
    }

    #[test]
    fn fingerprint_differs_on_first_middle_last_byte_change() {
        let base = solid_rgba(8, 8, 0x55);
        let mut bytes_first = base.bytes.to_vec();
        bytes_first[0] ^= 0x01;
        let mut bytes_mid = base.bytes.to_vec();
        let mid = bytes_mid.len() / 2;
        bytes_mid[mid] ^= 0x01;
        let mut bytes_last = base.bytes.to_vec();
        *bytes_last.last_mut().unwrap() ^= 0x01;

        let fp_base = fingerprint(&base);
        assert_ne!(fp_base, fingerprint(&img_data(8, 8, bytes_first)));
        assert_ne!(fp_base, fingerprint(&img_data(8, 8, bytes_mid)));
        assert_ne!(fp_base, fingerprint(&img_data(8, 8, bytes_last)));
    }

    #[test]
    fn fingerprint_differs_same_bytes_different_dimensions() {
        let bytes: Vec<u8> = (0..64).map(|i| i as u8).collect();
        let a = img_data(2, 8, bytes.clone());
        let b = img_data(4, 4, bytes);
        assert_ne!(fingerprint(&a), fingerprint(&b));
    }

    #[test]
    fn fingerprint_differs_on_different_len() {
        let a = img_data(2, 2, vec![0; 16]);
        let b = img_data(2, 2, vec![0; 15]);
        assert_ne!(fingerprint(&a), fingerprint(&b));
    }

    #[test]
    fn unchanged_image_skips_processing() {
        let mut seen = ImageSeen::default();
        let fp = fingerprint(&solid_rgba(2, 2, 1));
        let now = Instant::now();
        assert!(!seen.should_skip(&fp, now));
        seen.remember(fp.clone());
        assert!(seen.should_skip(&fp, now));
    }

    #[test]
    fn new_image_is_not_skipped() {
        let mut seen = ImageSeen::default();
        let a = fingerprint(&solid_rgba(2, 2, 1));
        let b = fingerprint(&solid_rgba(2, 2, 2));
        seen.remember(a);
        assert!(!seen.should_skip(&b, Instant::now()));
    }

    #[test]
    fn storage_failed_skips_until_deadline() {
        let t0 = Instant::now();
        let mut seen = ImageSeen::default();
        let fp = fingerprint(&solid_rgba(3, 3, 9));
        seen.storage_failed(fp.clone(), t0);
        assert!(seen.should_skip(&fp, t0));
        assert!(seen.should_skip(&fp, t0 + Duration::from_millis(4_999)));
        assert!(!seen.should_skip(&fp, t0 + SAVE_RETRY_DELAY));
    }

    #[test]
    fn storage_failed_other_image_does_not_wait() {
        let t0 = Instant::now();
        let mut seen = ImageSeen::default();
        let a = fingerprint(&solid_rgba(2, 2, 1));
        let b = fingerprint(&solid_rgba(2, 2, 2));
        seen.storage_failed(a, t0);
        assert!(!seen.should_skip(&b, t0));
    }

    #[test]
    fn remember_after_storage_failed_clears_gate() {
        let t0 = Instant::now();
        let mut seen = ImageSeen::default();
        let fp = fingerprint(&solid_rgba(2, 2, 7));
        seen.storage_failed(fp.clone(), t0);
        seen.remember(fp.clone());
        assert!(seen.should_skip(&fp, t0));
    }

    #[test]
    fn remember_other_image_clears_storage_retry() {
        let t0 = Instant::now();
        let mut seen = ImageSeen::default();
        let a = fingerprint(&solid_rgba(2, 2, 1));
        let b = fingerprint(&solid_rgba(2, 2, 2));
        seen.storage_failed(a.clone(), t0);
        seen.remember(b);
        assert!(!seen.should_skip(&a, t0));
    }

    #[test]
    fn settings_unchanged_keeps_last() {
        let mut seen = ImageSeen::default();
        let fp = fingerprint(&solid_rgba(1, 1, 0));
        seen.remember(fp.clone());
        seen.settings_changed(true, 10);
        seen.settings_changed(true, 10);
        assert!(seen.should_skip(&fp, Instant::now()));
    }

    #[test]
    fn settings_changed_forgets_last_and_gate() {
        let t0 = Instant::now();
        let mut seen = ImageSeen::default();
        let fp = fingerprint(&solid_rgba(2, 2, 3));
        seen.settings_changed(true, 10);
        seen.remember(fp.clone());
        seen.storage_failed(fp.clone(), t0);
        seen.settings_changed(true, 20);
        assert!(!seen.should_skip(&fp, t0));
    }

    #[test]
    fn first_settings_call_only_records() {
        let mut seen = ImageSeen::default();
        let fp = fingerprint(&solid_rgba(2, 2, 4));
        seen.remember(fp.clone());
        seen.settings_changed(false, 5);
        assert!(seen.should_skip(&fp, Instant::now()));
    }
}
