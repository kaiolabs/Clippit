use crate::meta::{ClipboardMeta, ClipboardMetaInsert};
use crate::types::{ClipboardEntry, ContentType};
use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use std::path::Path;
use std::time::Duration;

pub struct Storage {
    conn: Connection,
}

impl Storage {
    pub fn new<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        let conn = Connection::open(db_path)?;
        let storage = Self { conn };
        storage.initialize()?;
        Ok(storage)
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self { conn };
        storage.initialize()?;
        Ok(storage)
    }

    fn initialize(&self) -> Result<()> {
        // Configure SQLite for concurrent access (OCR thread writes while monitor reads)
        self.conn.pragma_update(None, "journal_mode", "WAL")?;
        self.conn.busy_timeout(Duration::from_secs(5))?; // Wait up to 5s for locks

        // Apagar de verdade: sem isto o SQLite só marca as páginas como livres e o texto apagado continua
        // legível no arquivo do banco (quem rouba o disco ou um backup lê o que a pessoa já apagou).
        self.conn.pragma_update(None, "secure_delete", "ON")?;

        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                content_type TEXT NOT NULL,
                content_text TEXT,
                content_data BLOB,
                image_path TEXT,
                thumbnail_data BLOB,
                timestamp TEXT NOT NULL
            )",
            [],
        )?;

        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_timestamp ON clipboard_history(timestamp DESC)",
            [],
        )?;

        // Migration: Add thumbnail_data column if it doesn't exist
        let _ = self.conn.execute(
            "ALTER TABLE clipboard_history ADD COLUMN thumbnail_data BLOB",
            [],
        );

        // Migration: Add image_path column if it doesn't exist
        let _ = self.conn.execute(
            "ALTER TABLE clipboard_history ADD COLUMN image_path TEXT",
            [],
        );

        // Migration: Add image_width column if it doesn't exist
        let _ = self.conn.execute(
            "ALTER TABLE clipboard_history ADD COLUMN image_width INTEGER",
            [],
        );

        // Migration: Add image_height column if it doesn't exist
        let _ = self.conn.execute(
            "ALTER TABLE clipboard_history ADD COLUMN image_height INTEGER",
            [],
        );

        // Migration: Add ocr_text column if it doesn't exist (for OCR feature)
        let _ = self
            .conn
            .execute("ALTER TABLE clipboard_history ADD COLUMN ocr_text TEXT", []);

        // Check if FTS5 table has ocr_text column (migration)
        let needs_fts_migration = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('clipboard_history_fts') WHERE name='ocr_text'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0)
            == 0;

        if needs_fts_migration {
            // Drop and recreate FTS5 table with ocr_text
            let _ = self
                .conn
                .execute("DROP TABLE IF EXISTS clipboard_history_fts", []);
            let _ = self
                .conn
                .execute("DROP TRIGGER IF EXISTS clipboard_history_ai", []);
            let _ = self
                .conn
                .execute("DROP TRIGGER IF EXISTS clipboard_history_au", []);
            let _ = self
                .conn
                .execute("DROP TRIGGER IF EXISTS clipboard_history_ad", []);
        }

        // Create FTS5 virtual table for fast text search (includes ocr_text)
        // NOTE: NOT using external content to avoid trigger complexity and "malformed database" errors
        // Data is duplicated in FTS5 table, but this is the recommended approach for reliability
        let _ = self.conn.execute(
            "CREATE VIRTUAL TABLE IF NOT EXISTS clipboard_history_fts
             USING fts5(content_text, ocr_text)",
            [],
        );

        self.ligar_secure_delete_do_fts();

        // Trigger to keep FTS5 table synchronized on INSERT (includes ocr_text)
        // COALESCE ensures NULL is converted to empty string (FTS5 doesn't support NULL)
        let _ = self.conn.execute(
            "CREATE TRIGGER IF NOT EXISTS clipboard_history_ai
             AFTER INSERT ON clipboard_history BEGIN
                 INSERT INTO clipboard_history_fts(rowid, content_text, ocr_text)
                 VALUES (new.id, COALESCE(new.content_text, ''), COALESCE(new.ocr_text, ''));
             END",
            [],
        );

        // Trigger to keep FTS5 table synchronized on UPDATE (includes ocr_text)
        // COALESCE ensures NULL is converted to empty string (FTS5 doesn't support NULL)
        // DELETE + INSERT approach is more reliable than UPDATE for FTS5
        let _ = self.conn.execute(
            "CREATE TRIGGER IF NOT EXISTS clipboard_history_au
             AFTER UPDATE ON clipboard_history BEGIN
                 DELETE FROM clipboard_history_fts WHERE rowid = old.id;
                 INSERT INTO clipboard_history_fts(rowid, content_text, ocr_text)
                 VALUES (new.id, COALESCE(new.content_text, ''), COALESCE(new.ocr_text, ''));
             END",
            [],
        );

        // Trigger to keep FTS5 table synchronized on DELETE
        let _ = self.conn.execute(
            "CREATE TRIGGER IF NOT EXISTS clipboard_history_ad
             AFTER DELETE ON clipboard_history BEGIN
                 DELETE FROM clipboard_history_fts WHERE rowid = old.id;
             END",
            [],
        );

        // Rebuild FTS5 index if table exists but is empty (migration case)
        let fts_count: Result<i64, _> =
            self.conn
                .query_row("SELECT COUNT(*) FROM clipboard_history_fts", [], |row| {
                    row.get(0)
                });
        let main_count: Result<i64, _> =
            self.conn
                .query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
                    row.get(0)
                });

        if let (Ok(fts_cnt), Ok(main_cnt)) = (fts_count, main_count) {
            if fts_cnt == 0 && main_cnt > 0 {
                // Rebuild FTS index from existing data (includes ocr_text)
                let _ = self.conn.execute(
                    "INSERT INTO clipboard_history_fts(rowid, content_text, ocr_text)
                     SELECT id, content_text, ocr_text FROM clipboard_history 
                     WHERE content_text IS NOT NULL OR ocr_text IS NOT NULL",
                    [],
                );
            }
        }

        self.conn.execute(
            "CREATE TABLE IF NOT EXISTS clipboard_meta (
                entry_id        INTEGER PRIMARY KEY,
                source_app_id   TEXT,
                source_wm_class TEXT,
                source_title    TEXT,
                formats         TEXT,
                files           TEXT,
                html            TEXT
            )",
            [],
        )?;

        self.conn.execute(
            "CREATE TRIGGER IF NOT EXISTS clipboard_meta_ad AFTER DELETE ON clipboard_history
             BEGIN DELETE FROM clipboard_meta WHERE entry_id = old.id; END",
            [],
        )?;

        Ok(())
    }

    /// O índice de busca (FTS5) guarda uma cópia do texto: sem o `secure-delete` dele, apagar a linha do
    /// histórico deixa o texto nos blocos do índice. A opção fica gravada no banco (SQLite 3.42 ou mais novo);
    /// numa versão que não conhece a opção o comando falha e o resto segue como antes.
    fn ligar_secure_delete_do_fts(&self) {
        let ja_ligado = self
            .conn
            .query_row(
                "SELECT v FROM clipboard_history_fts_config WHERE k = 'secure-delete'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|v| v == 1)
            .unwrap_or(false);
        if ja_ligado {
            return;
        }
        let _ = self.conn.execute(
            "INSERT INTO clipboard_history_fts(clipboard_history_fts, rank) VALUES('secure-delete', 1)",
            [],
        );
    }

    pub fn insert_meta(&self, entry_id: i64, meta: &ClipboardMetaInsert) -> Result<()> {
        let formats = if meta.formats.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&meta.formats)?)
        };
        let files = if meta.files.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&meta.files)?)
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO clipboard_meta
             (entry_id, source_app_id, source_wm_class, source_title, formats, files, html)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry_id,
                meta.source_app_id,
                meta.source_wm_class,
                meta.source_title,
                formats,
                files,
                meta.html,
            ],
        )?;
        Ok(())
    }

    pub fn get_meta(&self, entry_id: i64) -> Result<Option<ClipboardMeta>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_app_id, source_wm_class, source_title, formats, files, html
             FROM clipboard_meta WHERE entry_id = ?1",
        )?;
        let mut rows = stmt.query([entry_id])?;
        if let Some(row) = rows.next()? {
            let formats_raw: Option<String> = row.get(3)?;
            let files_raw: Option<String> = row.get(4)?;
            let formats: Vec<String> = formats_raw
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?
                .unwrap_or_default();
            let files: Vec<String> = files_raw
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?
                .unwrap_or_default();
            Ok(Some(ClipboardMeta {
                source_app_id: row.get(0)?,
                source_wm_class: row.get(1)?,
                source_title: row.get(2)?,
                formats,
                files,
                html: row.get(5)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn has_meta_table(&self) -> bool {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='clipboard_meta'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    pub fn insert(&self, entry: &ClipboardEntry) -> Result<i64> {
        let content_type_str = match entry.content_type {
            ContentType::Text => "text",
            ContentType::Image => "image",
        };

        let timestamp = entry.timestamp.to_rfc3339();

        self.conn.execute(
            "INSERT INTO clipboard_history (content_type, content_text, content_data, image_path, thumbnail_data, image_width, image_height, ocr_text, timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                content_type_str,
                entry.content_text,
                entry.content_data,
                entry.image_path,
                entry.thumbnail_data,
                entry.image_width,
                entry.image_height,
                entry.ocr_text,
                timestamp,
            ],
        )?;

        Ok(self.conn.last_insert_rowid())
    }

    pub fn get_recent(&self, limit: usize) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content_type, content_text, content_data, image_path, thumbnail_data, image_width, image_height, ocr_text, timestamp
             FROM clipboard_history
             ORDER BY timestamp DESC
             LIMIT ?1",
        )?;

        let entries = stmt.query_map([limit], |row| {
            let content_type_str: String = row.get(1)?;
            let content_type = match content_type_str.as_str() {
                "text" => ContentType::Text,
                "image" => ContentType::Image,
                _ => ContentType::Text,
            };

            let timestamp_str: String = row.get(9)?;
            let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                .unwrap_or_else(|_| Utc::now().into())
                .with_timezone(&Utc);

            Ok(ClipboardEntry {
                id: row.get(0)?,
                content_type,
                content_text: row.get(2)?,
                content_data: row.get(3)?,
                image_path: row.get(4)?,
                thumbnail_data: row.get(5)?,
                image_width: row.get(6)?,
                image_height: row.get(7)?,
                ocr_text: row.get(8)?,
                timestamp,
            })
        })?;

        let mut result = Vec::new();
        for entry in entries {
            result.push(entry?);
        }

        Ok(result)
    }

    /// Get recent entries without loading full image data (metadata only)
    /// This is optimized for listing - images return image_path and thumbnail_data
    pub fn get_recent_metadata(&self, limit: usize) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content_type, content_text, 
                    CASE 
                        WHEN content_type = 'image' THEN NULL 
                        ELSE content_data 
                    END as content_data,
                    image_path,
                    thumbnail_data,
                    image_width,
                    image_height,
                    ocr_text,
                    timestamp
             FROM clipboard_history
             ORDER BY timestamp DESC
             LIMIT ?1",
        )?;

        let entries = stmt.query_map([limit], |row| {
            let content_type_str: String = row.get(1)?;
            let content_type = match content_type_str.as_str() {
                "text" => ContentType::Text,
                "image" => ContentType::Image,
                _ => ContentType::Text,
            };

            let timestamp_str: String = row.get(9)?;
            let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                .unwrap_or_else(|_| Utc::now().into())
                .with_timezone(&Utc);

            Ok(ClipboardEntry {
                id: row.get(0)?,
                content_type,
                content_text: row.get(2)?,
                content_data: row.get(3)?, // Will be None for images due to CASE statement
                image_path: row.get(4)?,
                thumbnail_data: row.get(5)?, // Contains thumbnail for images
                image_width: row.get(6)?,
                image_height: row.get(7)?,
                ocr_text: row.get(8)?,
                timestamp,
            })
        })?;

        let mut result = Vec::new();
        for entry in entries {
            result.push(entry?);
        }

        Ok(result)
    }

    /// Get recent entries with offset (for infinite scroll)
    pub fn get_recent_metadata_with_offset(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content_type, content_text, 
                    CASE 
                        WHEN content_type = 'image' THEN NULL 
                        ELSE content_data 
                    END as content_data,
                    image_path,
                    thumbnail_data,
                    image_width,
                    image_height,
                    ocr_text,
                    timestamp
             FROM clipboard_history
             ORDER BY timestamp DESC
             LIMIT ?1 OFFSET ?2",
        )?;

        let entries = stmt.query_map([limit, offset], |row| {
            let content_type_str: String = row.get(1)?;
            let content_type = match content_type_str.as_str() {
                "text" => ContentType::Text,
                "image" => ContentType::Image,
                _ => ContentType::Text,
            };

            let timestamp_str: String = row.get(9)?;
            let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                .unwrap_or_else(|_| Utc::now().into())
                .with_timezone(&Utc);

            Ok(ClipboardEntry {
                id: row.get(0)?,
                content_type,
                content_text: row.get(2)?,
                content_data: row.get(3)?,
                image_path: row.get(4)?,
                thumbnail_data: row.get(5)?,
                image_width: row.get(6)?,
                image_height: row.get(7)?,
                ocr_text: row.get(8)?,
                timestamp,
            })
        })?;

        let mut result = Vec::new();
        for entry in entries {
            result.push(entry?);
        }

        Ok(result)
    }

    pub fn get_by_id(&self, id: i64) -> Result<Option<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, content_type, content_text, content_data, image_path, thumbnail_data, image_width, image_height, ocr_text, timestamp
             FROM clipboard_history
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query([id])?;

        if let Some(row) = rows.next()? {
            let content_type_str: String = row.get(1)?;
            let content_type = match content_type_str.as_str() {
                "text" => ContentType::Text,
                "image" => ContentType::Image,
                _ => ContentType::Text,
            };

            let timestamp_str: String = row.get(9)?;
            let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                .unwrap_or_else(|_| Utc::now().into())
                .with_timezone(&Utc);

            Ok(Some(ClipboardEntry {
                id: row.get(0)?,
                content_type,
                content_text: row.get(2)?,
                content_data: row.get(3)?,
                image_path: row.get(4)?,
                thumbnail_data: row.get(5)?,
                image_width: row.get(6)?,
                image_height: row.get(7)?,
                ocr_text: row.get(8)?,
                timestamp,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn count(&self) -> Result<usize> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
                    row.get(0)
                })?;
        Ok(count as usize)
    }

    pub fn all_ids(&self) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self.conn.prepare("SELECT id FROM clipboard_history")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        let mut ids = std::collections::HashSet::new();
        for row in rows {
            ids.insert(row?);
        }
        Ok(ids)
    }

    pub fn prune_old(&self, keep_count: usize) -> Result<usize> {
        let count = self.count()?;

        if count <= keep_count {
            return Ok(0);
        }

        let to_delete = count - keep_count;

        let deleted = self.conn.execute(
            "DELETE FROM clipboard_history
             WHERE id IN (
                 SELECT id FROM clipboard_history
                 ORDER BY timestamp ASC
                 LIMIT ?1
             )",
            [to_delete],
        )?;

        Ok(deleted)
    }

    pub fn delete_by_id(&self, id: i64) -> Result<bool> {
        // First, get the entry to check if it has an image file to delete
        if let Some(entry) = self.get_by_id(id)? {
            if let Some(image_path) = entry.image_path {
                // Try to delete the image file (ignore errors if file doesn't exist)
                let _ = std::fs::remove_file(&image_path);
            }
        }

        let deleted = self
            .conn
            .execute("DELETE FROM clipboard_history WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }

    pub fn clear(&self) -> Result<usize> {
        self.clear_except(&std::collections::HashSet::new())
    }

    /// Apaga todo o histórico exceto os IDs listados (fixados no banco).
    pub fn clear_except(&self, manter: &std::collections::HashSet<i64>) -> Result<usize> {
        let entries = self.get_recent(100_000)?;
        let mut deleted = 0usize;
        for entry in entries {
            if manter.contains(&entry.id) {
                continue;
            }
            let _ = self.delete_by_id(entry.id)?;
            deleted += 1;
        }
        Ok(deleted)
    }

    /// Remove entradas mais antigas que `dias` (relativo a agora).
    pub fn delete_older_than(
        &self,
        dias: u32,
        manter: &std::collections::HashSet<i64>,
    ) -> Result<usize> {
        if dias == 0 {
            return Ok(0);
        }
        let cutoff = (Utc::now() - chrono::Duration::days(dias as i64)).to_rfc3339();
        let ids: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM clipboard_history WHERE timestamp < ?1 ORDER BY id")?;
            let rows = stmt.query_map([&cutoff], |row| row.get(0))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let mut deleted = 0usize;
        for id in ids {
            if manter.contains(&id) {
                continue;
            }
            if self.delete_by_id(id)? {
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// Apaga entradas copiadas desde `desde` (cronológico).
    pub fn delete_since(
        &self,
        desde: DateTime<Utc>,
        manter: &std::collections::HashSet<i64>,
    ) -> Result<usize> {
        let cutoff = desde.to_rfc3339();
        let ids: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM clipboard_history WHERE timestamp >= ?1 ORDER BY id")?;
            let rows = stmt.query_map([&cutoff], |row| row.get(0))?;
            rows.filter_map(|r| r.ok()).collect()
        };
        let mut deleted = 0usize;
        for id in ids {
            if manter.contains(&id) {
                continue;
            }
            if self.delete_by_id(id)? {
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// Search in ALL history entries (no limit) - metadata only for images
    /// Uses FTS5 for fast text search when possible
    pub fn search(&self, query: &str) -> Result<Vec<ClipboardEntry>> {
        // Determine if we should use FTS5 (fast) or LIKE (compatible)
        // FTS5 is faster but doesn't support % wildcards
        let use_fts = !query.contains('%') && !query.contains('_') && !query.is_empty();

        if use_fts {
            // Fast FTS5 search with prefix matching
            // Add * to each word for prefix search: "lingua" → "lingua*"
            // FTS5 will search in ALL columns (content_text AND ocr_text)
            let fts_query = query
                .split_whitespace()
                .map(|word| format!("{}*", word))
                .collect::<Vec<_>>()
                .join(" OR ");

            let mut stmt = self.conn.prepare(
                "SELECT h.id, h.content_type, h.content_text,
                        CASE
                            WHEN h.content_type = 'image' THEN NULL
                            ELSE h.content_data
                        END as content_data,
                        h.image_path,
                        h.thumbnail_data,
                        h.image_width,
                        h.image_height,
                        h.ocr_text,
                        h.timestamp
                 FROM clipboard_history h
                 INNER JOIN clipboard_history_fts fts ON h.id = fts.rowid
                 WHERE clipboard_history_fts MATCH ?1
                 ORDER BY h.timestamp DESC",
            )?;

            let entries = stmt
                .query_map(params![&fts_query], |row| {
                    let content_type_str: String = row.get(1)?;
                    let content_type = match content_type_str.as_str() {
                        "text" => ContentType::Text,
                        "image" => ContentType::Image,
                        _ => ContentType::Text,
                    };

                    let timestamp_str: String = row.get(9)?;
                    let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                        .unwrap_or_else(|_| Utc::now().into())
                        .with_timezone(&Utc);

                    Ok(ClipboardEntry {
                        id: row.get(0)?,
                        content_type,
                        content_text: row.get(2)?,
                        content_data: row.get(3)?,
                        image_path: row.get(4)?,
                        thumbnail_data: row.get(5)?,
                        image_width: row.get(6)?,
                        image_height: row.get(7)?,
                        ocr_text: row.get(8)?,
                        timestamp,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;

            Ok(entries)
        } else {
            // Fallback to LIKE for pattern matching
            let search_pattern = format!("%{}%", query);

            let mut stmt = self.conn.prepare(
                "SELECT id, content_type, content_text,
                        CASE
                            WHEN content_type = 'image' THEN NULL
                            ELSE content_data
                        END as content_data,
                        image_path,
                        thumbnail_data,
                        image_width,
                        image_height,
                        ocr_text,
                        timestamp
                 FROM clipboard_history
                 WHERE content_text LIKE ?1
                    OR image_path LIKE ?1
                    OR ocr_text LIKE ?1
                 ORDER BY timestamp DESC",
            )?;

            let entries = stmt
                .query_map([&search_pattern], |row| {
                    let content_type_str: String = row.get(1)?;
                    let content_type = match content_type_str.as_str() {
                        "text" => ContentType::Text,
                        "image" => ContentType::Image,
                        _ => ContentType::Text,
                    };

                    let timestamp_str: String = row.get(9)?;
                    let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                        .unwrap_or_else(|_| Utc::now().into())
                        .with_timezone(&Utc);

                    Ok(ClipboardEntry {
                        id: row.get(0)?,
                        content_type,
                        content_text: row.get(2)?,
                        content_data: row.get(3)?, // Will be None for images due to CASE
                        image_path: row.get(4)?,
                        thumbnail_data: row.get(5)?,
                        image_width: row.get(6)?,
                        image_height: row.get(7)?,
                        ocr_text: row.get(8)?,
                        timestamp,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;

            Ok(entries)
        }
    }

    /// Atualiza texto OCR de uma entrada existente (usado pelo OCR processor)
    pub fn update_ocr_text(&self, id: i64, ocr_text: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE clipboard_history SET ocr_text = ?1 WHERE id = ?2",
            params![ocr_text, id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contem(bytes: &[u8], agulha: &str) -> bool {
        bytes
            .windows(agulha.len())
            .any(|janela| janela == agulha.as_bytes())
    }

    /// Lê o banco e o `-wal` (onde as gravações recentes ficam até o checkpoint).
    fn bytes_do_banco(caminho: &Path) -> Vec<u8> {
        let mut tudo = std::fs::read(caminho).unwrap_or_default();
        let mut wal = caminho.as_os_str().to_owned();
        wal.push("-wal");
        tudo.extend(std::fs::read(std::path::PathBuf::from(wal)).unwrap_or_default());
        tudo
    }

    /// Apagar uma entrada tem de tirar o texto do arquivo do banco e do índice de busca, não só marcar a
    /// página como livre. O texto também fica indexado em `clipboard_history_fts`.
    #[test]
    fn apagar_tira_o_texto_do_banco_e_do_indice_de_busca() {
        let pasta =
            std::env::temp_dir().join(format!("clippit-storage-secure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let banco = pasta.join("historico.db");

        let marca = "marcaunicasecuredelete7f3a91c2";
        let storage = Storage::new(&banco).unwrap();
        let id = storage
            .insert(&ClipboardEntry::new_text(format!("antes {marca} depois")))
            .unwrap();
        // Entradas vizinhas: o apagamento não pode levar nada além do item pedido.
        let vizinho = storage
            .insert(&ClipboardEntry::new_text(
                "texto vizinho que deve ficar".into(),
            ))
            .unwrap();
        assert!(
            contem(&bytes_do_banco(&banco), marca),
            "o teste não prova nada se o texto nem chegou ao arquivo"
        );
        assert_eq!(storage.search(marca).unwrap().len(), 1);

        assert!(storage.delete_by_id(id).unwrap());
        storage
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();

        let depois = bytes_do_banco(&banco);
        assert!(
            !contem(&depois, marca),
            "o texto apagado continua legível no arquivo do banco"
        );
        assert!(storage.search(marca).unwrap().is_empty());
        assert!(storage.get_by_id(vizinho).unwrap().is_some());
        assert!(contem(&depois, "texto vizinho que deve ficar"));

        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn secure_delete_fica_ligado_na_conexao_e_no_indice() {
        let storage = Storage::in_memory().unwrap();
        let ligado: i64 = storage
            .conn
            .query_row("PRAGMA secure_delete", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ligado, 1);
        let fts: i64 = storage
            .conn
            .query_row(
                "SELECT v FROM clipboard_history_fts_config WHERE k = 'secure-delete'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fts, 1);
        // Inicializar de novo (próxima partida do daemon) não estraga nada.
        storage.initialize().unwrap();
    }

    #[test]
    fn test_storage_creation() {
        let storage = Storage::in_memory().unwrap();
        assert_eq!(storage.count().unwrap(), 0);
    }

    #[test]
    fn test_insert_and_retrieve() {
        let storage = Storage::in_memory().unwrap();
        let entry = ClipboardEntry::new_text("Test content".to_string());

        let id = storage.insert(&entry).unwrap();
        assert!(id > 0);

        let retrieved = storage.get_by_id(id).unwrap().unwrap();
        assert_eq!(retrieved.content_text, Some("Test content".to_string()));
    }

    #[test]
    fn test_prune_old() {
        let storage = Storage::in_memory().unwrap();

        for i in 0..10 {
            let entry = ClipboardEntry::new_text(format!("Entry {}", i));
            storage.insert(&entry).unwrap();
        }

        assert_eq!(storage.count().unwrap(), 10);

        let deleted = storage.prune_old(5).unwrap();
        assert_eq!(deleted, 5);
        assert_eq!(storage.count().unwrap(), 5);
    }

    #[test]
    fn clear_except_mantem_ids() {
        use std::collections::HashSet;
        let storage = Storage::in_memory().unwrap();
        let a = storage
            .insert(&ClipboardEntry::new_text("manter".to_string()))
            .unwrap();
        let _b = storage
            .insert(&ClipboardEntry::new_text("apagar".to_string()))
            .unwrap();
        let mut manter = HashSet::new();
        manter.insert(a);
        let n = storage.clear_except(&manter).unwrap();
        assert_eq!(n, 1);
        assert_eq!(storage.count().unwrap(), 1);
        assert!(storage.get_by_id(a).unwrap().is_some());
    }

    #[test]
    fn delete_older_than_remove_antigos() {
        use chrono::{Duration, Utc};
        use std::collections::HashSet;
        let storage = Storage::in_memory().unwrap();
        let recente = storage
            .insert(&ClipboardEntry::new_text("novo".to_string()))
            .unwrap();
        let mut velho = ClipboardEntry::new_text("antigo".to_string());
        velho.timestamp = Utc::now() - Duration::days(40);
        storage.insert(&velho).unwrap();
        let n = storage.delete_older_than(30, &HashSet::new()).unwrap();
        assert_eq!(n, 1);
        assert_eq!(storage.count().unwrap(), 1);
        assert!(storage.get_by_id(recente).unwrap().is_some());
    }

    #[test]
    fn clipboard_meta_tabela_nova_e_antiga() {
        let storage = Storage::in_memory().unwrap();
        assert!(storage.has_meta_table());
        let id = storage
            .insert(&ClipboardEntry::new_text("x".to_string()))
            .unwrap();
        storage
            .insert_meta(
                id,
                &ClipboardMetaInsert {
                    formats: vec!["text/plain".to_string()],
                    ..Default::default()
                },
            )
            .unwrap();
        let m = storage.get_meta(id).unwrap().unwrap();
        assert_eq!(m.formats, vec!["text/plain"]);
    }

    #[test]
    fn clipboard_meta_apagada_com_entrada() {
        let storage = Storage::in_memory().unwrap();
        let id = storage
            .insert(&ClipboardEntry::new_text("x".to_string()))
            .unwrap();
        storage
            .insert_meta(id, &ClipboardMetaInsert::default())
            .unwrap();
        assert!(storage.delete_by_id(id).unwrap());
        assert!(storage.get_meta(id).unwrap().is_none());
    }

    #[test]
    fn clipboard_meta_clear_except() {
        use std::collections::HashSet;
        let storage = Storage::in_memory().unwrap();
        let a = storage
            .insert(&ClipboardEntry::new_text("manter".to_string()))
            .unwrap();
        let b = storage
            .insert(&ClipboardEntry::new_text("apagar".to_string()))
            .unwrap();
        storage
            .insert_meta(a, &ClipboardMetaInsert::default())
            .unwrap();
        storage
            .insert_meta(b, &ClipboardMetaInsert::default())
            .unwrap();
        let mut manter = HashSet::new();
        manter.insert(a);
        storage.clear_except(&manter).unwrap();
        assert!(storage.get_meta(b).unwrap().is_none());
        assert!(storage.get_meta(a).unwrap().is_some());
    }

    #[test]
    fn clipboard_meta_delete_older_than() {
        use chrono::{Duration, Utc};
        use std::collections::HashSet;
        let storage = Storage::in_memory().unwrap();
        let recente = storage
            .insert(&ClipboardEntry::new_text("novo".to_string()))
            .unwrap();
        let mut velho = ClipboardEntry::new_text("antigo".to_string());
        velho.timestamp = Utc::now() - Duration::days(40);
        let antigo = storage.insert(&velho).unwrap();
        storage
            .insert_meta(antigo, &ClipboardMetaInsert::default())
            .unwrap();
        storage
            .insert_meta(recente, &ClipboardMetaInsert::default())
            .unwrap();
        storage.delete_older_than(30, &HashSet::new()).unwrap();
        assert!(storage.get_meta(antigo).unwrap().is_none());
        assert!(storage.get_meta(recente).unwrap().is_some());
    }

    #[test]
    fn clipboard_meta_delete_since() {
        use chrono::{Duration, Utc};
        use std::collections::HashSet;
        let storage = Storage::in_memory().unwrap();
        let mut velho = ClipboardEntry::new_text("antigo".to_string());
        velho.timestamp = Utc::now() - Duration::minutes(30);
        let id = storage.insert(&velho).unwrap();
        storage
            .insert_meta(id, &ClipboardMetaInsert::default())
            .unwrap();
        storage
            .delete_since(Utc::now() - Duration::hours(1), &HashSet::new())
            .unwrap();
        assert!(storage.get_meta(id).unwrap().is_none());
    }

    #[test]
    fn delete_since_apaga_arquivo_imagem() {
        use chrono::{Duration, Utc};
        use std::collections::HashSet;
        let dir = std::env::temp_dir().join(format!("a1-img-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("x.png");
        std::fs::write(&img_path, b"png").unwrap();
        let storage = Storage::in_memory().unwrap();
        let mut entry = ClipboardEntry::new_image(img_path.to_string_lossy().into(), None);
        entry.timestamp = Utc::now() - Duration::minutes(5);
        let id = storage.insert(&entry).unwrap();
        let n = storage
            .delete_since(Utc::now() - Duration::hours(1), &HashSet::new())
            .unwrap();
        assert_eq!(n, 1);
        assert!(storage.get_by_id(id).unwrap().is_none());
        assert!(!img_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
