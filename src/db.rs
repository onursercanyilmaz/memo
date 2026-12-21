use rusqlite::{params, Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Text,
    Link,
    Code,
    Image,
    Files,
}

impl ClipKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClipKind::Text => "text",
            ClipKind::Link => "link",
            ClipKind::Code => "code",
            ClipKind::Image => "image",
            ClipKind::Files => "files",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "link" => ClipKind::Link,
            "code" => ClipKind::Code,
            "image" => ClipKind::Image,
            "files" => ClipKind::Files,
            _ => ClipKind::Text,
        }
    }

    #[allow(dead_code)]
    pub fn badge_label(&self) -> &'static str {
        self.badge_label_lang(true)
    }

    pub fn badge_label_lang(&self, turkish: bool) -> &'static str {
        match (self, turkish) {
            (ClipKind::Text, _) => "TXT",
            (ClipKind::Link, _) => "URL",
            (ClipKind::Code, true) => "KOD",
            (ClipKind::Code, false) => "CODE",
            (ClipKind::Image, _) => "IMG",
            (ClipKind::Files, true) => "DOSYA",
            (ClipKind::Files, false) => "FILE",
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ClipItem {
    pub id: i64,
    pub kind: ClipKind,
    pub content_text: String,
    pub preview_line: String,
    pub html_data: Option<String>,
    pub rtf_data: Option<String>,
    pub image_path: Option<String>,
    pub image_width: i32,
    pub image_height: i32,
    pub file_paths: Option<String>,
    pub source_app: String,
    pub content_hash: String,
    pub pinned: bool,
    pub folder_id: Option<i64>,
    pub use_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Pinned,
    Text,
    Image,
    Link,
    Files,
    Folder(i64),
}

pub struct NewClip {
    pub kind: ClipKind,
    pub content_text: String,
    pub html_data: Option<String>,
    pub rtf_data: Option<String>,
    pub image_path: Option<String>,
    pub image_width: i32,
    pub image_height: i32,
    pub file_paths: Option<String>,
    pub source_app: String,
    pub content_hash: String,
}

pub struct Database {
    conn: Connection,
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn detect_text_kind(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if !trimmed.contains('\n')
        && (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.contains(' ')
    {
        return ClipKind::Link;
    }
    let code_signals = [
        "fn ", "let ", "const ", "function ", "class ", "import ", "export ", "def ", "return ",
        "SELECT ", "INSERT ", "UPDATE ", "CREATE TABLE", "=>", "->", "::", "pub ", "#include",
    ];
    let has_braces = trimmed.contains('{') && trimmed.contains('}');
    let multi_line = trimmed.lines().count() >= 2;
    if (multi_line && has_braces) || code_signals.iter().any(|sig| trimmed.contains(sig)) {
        return ClipKind::Code;
    }
    ClipKind::Text
}

pub fn make_preview_line(text: &str, max_chars: usize) -> String {
    let single: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    for (i, ch) in single.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    if out.is_empty() {
        "(boş)".to_string()
    } else {
        out
    }
}

pub fn is_voice_clip(item: &ClipItem) -> bool {
    let s = item.source_app.as_str();
    s.contains("Voice") || s.contains("Ses") || s.contains("🎤")
}

pub fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.trim().as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push_str(&format!("{:02X}", other));
            }
        }
    }
    out
}

pub fn web_search_url(query: &str) -> String {
    format!("https://www.google.com/search?q={}", url_encode_query(query))
}

pub fn build_fts_query(search: &str) -> Option<String> {
    let tokens: Vec<&str> = search
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let parts: Vec<String> = tokens.into_iter().map(|t| format!("\"{}\"*", t)).collect();
    Some(parts.join(" AND "))
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch == '\\' || ch == '%' || ch == '_' {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

impl Database {
    pub fn open(path: &Path) -> SqlResult<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA cache_size = -2000;
            PRAGMA temp_store = MEMORY;
            ",
        )?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> SqlResult<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> SqlResult<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS folders (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                name        TEXT NOT NULL UNIQUE,
                color       TEXT NOT NULL DEFAULT '#4F8CFF',
                created_at  INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS clips (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                kind          TEXT NOT NULL,
                content_text  TEXT NOT NULL,
                preview_line  TEXT NOT NULL,
                html_data     TEXT,
                rtf_data      TEXT,
                image_path    TEXT,
                image_width   INTEGER NOT NULL DEFAULT 0,
                image_height  INTEGER NOT NULL DEFAULT 0,
                file_paths    TEXT,
                source_app    TEXT NOT NULL DEFAULT '',
                content_hash  TEXT NOT NULL,
                pinned        INTEGER NOT NULL DEFAULT 0,
                folder_id     INTEGER REFERENCES folders(id) ON DELETE SET NULL,
                use_count     INTEGER NOT NULL DEFAULT 1,
                created_at    INTEGER NOT NULL,
                updated_at    INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_clips_sort ON clips(pinned DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_clips_hash ON clips(content_hash);
            CREATE INDEX IF NOT EXISTS idx_clips_kind ON clips(kind);
            CREATE INDEX IF NOT EXISTS idx_clips_folder ON clips(folder_id);

            CREATE VIRTUAL TABLE IF NOT EXISTS clips_fts USING fts5(
                content_text,
                source_app,
                content='clips',
                content_rowid='id'
            );

            CREATE TRIGGER IF NOT EXISTS clips_ai AFTER INSERT ON clips BEGIN
                INSERT INTO clips_fts(rowid, content_text, source_app)
                VALUES (new.id, new.content_text, new.source_app);
            END;

            CREATE TRIGGER IF NOT EXISTS clips_ad AFTER DELETE ON clips BEGIN
                INSERT INTO clips_fts(clips_fts, rowid, content_text, source_app)
                VALUES ('delete', old.id, old.content_text, old.source_app);
            END;

            CREATE TRIGGER IF NOT EXISTS clips_au AFTER UPDATE ON clips BEGIN
                INSERT INTO clips_fts(clips_fts, rowid, content_text, source_app)
                VALUES ('delete', old.id, old.content_text, old.source_app);
                INSERT INTO clips_fts(rowid, content_text, source_app)
                VALUES (new.id, new.content_text, new.source_app);
            END;
            ",
        )
    }

    pub fn upsert_clip(&self, clip: NewClip) -> SqlResult<i64> {
        let now = now_unix();
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM clips WHERE content_hash = ?1 LIMIT 1",
                params![clip.content_hash],
                |r| r.get(0),
            )
            .ok();

        if let Some(id) = existing {
            self.conn.execute(
                "UPDATE clips SET updated_at = ?1, use_count = use_count + 1, source_app = ?2 WHERE id = ?3",
                params![now, clip.source_app, id],
            )?;
            return Ok(id);
        }

        let preview = make_preview_line(&clip.content_text, 120);
        self.conn.execute(
            "INSERT INTO clips (
                kind, content_text, preview_line, html_data, rtf_data,
                image_path, image_width, image_height, file_paths,
                source_app, content_hash, pinned, folder_id, use_count,
                created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, NULL, 1, ?12, ?12)",
            params![
                clip.kind.as_str(),
                clip.content_text,
                preview,
                clip.html_data,
                clip.rtf_data,
                clip.image_path,
                clip.image_width,
                clip.image_height,
                clip.file_paths,
                clip.source_app,
                clip.content_hash,
                now
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn query_clips(
        &self,
        search: &str,
        tab: FilterTab,
        limit: usize,
        offset: usize,
    ) -> SqlResult<Vec<ClipItem>> {
        let trimmed = search.trim();
        if !trimmed.is_empty() {
            if let Some(fts_expr) = build_fts_query(trimmed) {
                let fts_items = self.query_clips_internal(Some((&fts_expr, true)), tab, limit, offset)?;
                if !fts_items.is_empty() || offset > 0 {
                    return Ok(fts_items);
                }
            }
            return self.query_clips_internal(Some((trimmed, false)), tab, limit, offset);
        }
        self.query_clips_internal(None, tab, limit, offset)
    }

    fn query_clips_internal(
        &self,
        search_mode: Option<(&str, bool)>,
        tab: FilterTab,
        limit: usize,
        offset: usize,
    ) -> SqlResult<Vec<ClipItem>> {
        let mut where_clauses: Vec<String> = Vec::new();
        let mut bind_values: Vec<rusqlite::types::Value> = Vec::new();

        match tab {
            FilterTab::All => {}
            FilterTab::Pinned => where_clauses.push("c.pinned = 1".to_string()),
            FilterTab::Text => {
                where_clauses.push("(c.kind = 'text' OR c.kind = 'code')".to_string())
            }
            FilterTab::Image => where_clauses.push("c.kind = 'image'".to_string()),
            FilterTab::Link => where_clauses.push("c.kind = 'link'".to_string()),
            FilterTab::Files => where_clauses.push("c.kind = 'files'".to_string()),
            FilterTab::Folder(fid) => {
                where_clauses.push("c.folder_id = ?".to_string());
                bind_values.push(fid.into());
            }
        }

        if let Some((term, use_fts)) = search_mode {
            if use_fts {
                where_clauses.push(
                    "c.id IN (SELECT rowid FROM clips_fts WHERE clips_fts MATCH ?)".to_string(),
                );
                bind_values.push(term.to_string().into());
            } else {
                let like_pattern = format!("%{}%", escape_like(term));
                where_clauses.push(
                    "(c.content_text LIKE ? ESCAPE '\\' OR c.source_app LIKE ? ESCAPE '\\')"
                        .to_string(),
                );
                bind_values.push(like_pattern.clone().into());
                bind_values.push(like_pattern.into());
            }
        }

        let where_sql = if where_clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_clauses.join(" AND "))
        };

        let sql = format!(
            "SELECT c.id, c.kind, c.content_text, c.preview_line, c.html_data, c.rtf_data,
                    c.image_path, c.image_width, c.image_height, c.file_paths,
                    c.source_app, c.content_hash, c.pinned, c.folder_id,
                    c.use_count, c.created_at, c.updated_at
             FROM clips c
             {}
             ORDER BY c.pinned DESC, c.updated_at DESC
             LIMIT ? OFFSET ?",
            where_sql
        );

        bind_values.push((limit as i64).into());
        bind_values.push((offset as i64).into());

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind_values), |row| {
            let kind_str: String = row.get(1)?;
            let pinned_int: i64 = row.get(12)?;
            Ok(ClipItem {
                id: row.get(0)?,
                kind: ClipKind::from_str(&kind_str),
                content_text: row.get(2)?,
                preview_line: row.get(3)?,
                html_data: row.get(4)?,
                rtf_data: row.get(5)?,
                image_path: row.get(6)?,
                image_width: row.get(7)?,
                image_height: row.get(8)?,
                file_paths: row.get(9)?,
                source_app: row.get(10)?,
                content_hash: row.get(11)?,
                pinned: pinned_int != 0,
                folder_id: row.get(13)?,
                use_count: row.get(14)?,
                created_at: row.get(15)?,
                updated_at: row.get(16)?,
            })
        })?;

        let mut items = Vec::new();
        for r in rows {
            items.push(r?);
        }
        Ok(items)
    }

    pub fn toggle_pin(&self, id: i64) -> SqlResult<bool> {
        self.conn.execute(
            "UPDATE clips SET pinned = CASE WHEN pinned = 0 THEN 1 ELSE 0 END WHERE id = ?1",
            params![id],
        )?;
        let pinned: i64 = self.conn.query_row(
            "SELECT pinned FROM clips WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        Ok(pinned != 0)
    }

    pub fn set_clip_folder(&self, id: i64, folder_id: Option<i64>) -> SqlResult<()> {
        self.conn.execute(
            "UPDATE clips SET folder_id = ?1 WHERE id = ?2",
            params![folder_id, id],
        )?;
        Ok(())
    }

    pub fn delete_clip(&self, id: i64) -> SqlResult<()> {
        let img: Option<String> = self
            .conn
            .query_row(
                "SELECT image_path FROM clips WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        self.conn
            .execute("DELETE FROM clips WHERE id = ?1", params![id])?;
        if let Some(p) = img {
            let _ = fs::remove_file(p);
        }
        Ok(())
    }

    pub fn clear_unpinned(&self) -> SqlResult<usize> {
        let count = self.conn.execute(
            "DELETE FROM clips WHERE pinned = 0 AND folder_id IS NULL",
            [],
        )?;
        Ok(count)
    }

    pub fn touch_clip(&self, id: i64) -> SqlResult<()> {
        let now = now_unix();
        self.conn.execute(
            "UPDATE clips SET updated_at = ?1, use_count = use_count + 1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn update_clip_text(&self, id: i64, new_text: &str, new_hash: &str) -> SqlResult<()> {
        let now = now_unix();
        let kind = detect_text_kind(new_text);
        let preview = make_preview_line(new_text, 120);
        self.conn.execute(
            "UPDATE clips SET content_text = ?1, preview_line = ?2, kind = ?3, content_hash = ?4, updated_at = ?5 WHERE id = ?6",
            params![new_text, preview, kind.as_str(), new_hash, now, id],
        )?;
        Ok(())
    }

    pub fn list_folders(&self) -> SqlResult<Vec<Folder>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, color, created_at FROM folders ORDER BY name ASC")?;
        let rows = stmt.query_map([], |r| {
            Ok(Folder {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn create_folder(&self, name: &str, color: &str) -> SqlResult<i64> {
        let now = now_unix();
        self.conn.execute(
            "INSERT INTO folders (name, color, created_at) VALUES (?1, ?2, ?3)",
            params![name.trim(), color, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn delete_folder(&self, id: i64) -> SqlResult<()> {
        self.conn
            .execute("DELETE FROM folders WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Retention cleanup: NEVER deletes pinned items or items assigned to a folder.
    pub fn enforce_retention(
        &self,
        max_items: usize,
        retention_days: u32,
        images_dir: Option<&Path>,
    ) -> SqlResult<usize> {
        let mut deleted = 0usize;
        if retention_days > 0 {
            let cutoff = now_unix() - (retention_days as i64) * 86_400;
            deleted += self.conn.execute(
                "DELETE FROM clips WHERE pinned = 0 AND folder_id IS NULL AND updated_at < ?1",
                params![cutoff],
            )?;
        }

        let ungrouped_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE pinned = 0 AND folder_id IS NULL",
            [],
            |r| r.get(0),
        )?;

        if ungrouped_count as usize > max_items {
            let excess = ungrouped_count as usize - max_items;
            deleted += self.conn.execute(
                "DELETE FROM clips WHERE id IN (
                    SELECT id FROM clips
                    WHERE pinned = 0 AND folder_id IS NULL
                    ORDER BY updated_at ASC
                    LIMIT ?1
                )",
                params![excess as i64],
            )?;
        }

        if deleted > 0 {
            if let Some(dir) = images_dir {
                self.cleanup_orphan_images(dir);
            }
        }
        Ok(deleted)
    }

    fn cleanup_orphan_images(&self, images_dir: &Path) {
        let mut live_paths = HashSet::new();
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT image_path FROM clips WHERE image_path IS NOT NULL")
        {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for p in rows.flatten() {
                    live_paths.insert(p);
                }
            }
        }

        if let Ok(entries) = fs::read_dir(images_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let s = p.to_string_lossy().to_string();
                    if !live_paths.contains(&s) {
                        let _ = fs::remove_file(p);
                    }
                }
            }
        }
    }

    pub fn stats(&self) -> (usize, usize) {
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM clips", [], |r| r.get(0))
            .unwrap_or(0);
        let pinned: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM clips WHERE pinned = 1", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        (total as usize, pinned as usize)
    }

    pub fn export_backup(&self) -> Result<String, String> {
        let folders = self.list_folders().map_err(|e| e.to_string())?;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT c.kind, c.content_text, c.html_data, c.rtf_data, c.source_app,
                        c.content_hash, c.pinned, f.name
                 FROM clips c
                 LEFT JOIN folders f ON c.folder_id = f.id
                 WHERE c.pinned = 1 OR c.folder_id IS NOT NULL
                 ORDER BY c.updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(BackupClip {
                    kind: r.get(0)?,
                    content_text: r.get(1)?,
                    html_data: r.get(2)?,
                    rtf_data: r.get(3)?,
                    source_app: r.get(4)?,
                    content_hash: r.get(5)?,
                    pinned: r.get::<_, i64>(6)? != 0,
                    folder_name: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut clips = Vec::new();
        for row in rows {
            clips.push(row.map_err(|e| e.to_string())?);
        }
        let backup = BackupData {
            version: 1,
            folders: folders
                .into_iter()
                .map(|f| BackupFolder {
                    name: f.name,
                    color: f.color,
                })
                .collect(),
            clips,
        };
        serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())
    }

    pub fn import_backup(&self, json: &str) -> Result<usize, String> {
        let data: BackupData = serde_json::from_str(json).map_err(|e| e.to_string())?;
        for f in &data.folders {
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO folders (name, color, created_at) VALUES (?1, ?2, ?3)",
                params![f.name.trim(), f.color, now_unix()],
            );
        }
        let folders = self.list_folders().map_err(|e| e.to_string())?;
        let mut imported = 0usize;
        for c in data.clips {
            let fid = c
                .folder_name
                .as_ref()
                .and_then(|name| folders.iter().find(|f| &f.name == name).map(|f| f.id));
            let id = self
                .upsert_clip(NewClip {
                    kind: ClipKind::from_str(&c.kind),
                    content_text: c.content_text,
                    html_data: c.html_data,
                    rtf_data: c.rtf_data,
                    image_path: None,
                    image_width: 0,
                    image_height: 0,
                    file_paths: None,
                    source_app: c.source_app,
                    content_hash: c.content_hash,
                })
                .map_err(|e| e.to_string())?;
            if c.pinned {
                let _ = self
                    .conn
                    .execute("UPDATE clips SET pinned = 1 WHERE id = ?1", params![id]);
            }
            if fid.is_some() {
                let _ = self.set_clip_folder(id, fid);
            }
            imported += 1;
        }
        Ok(imported)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupFolder {
    pub name: String,
    pub color: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupClip {
    pub kind: String,
    pub content_text: String,
    pub html_data: Option<String>,
    pub rtf_data: Option<String>,
    pub source_app: String,
    pub content_hash: String,
    pub pinned: bool,
    pub folder_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupData {
    pub version: u32,
    pub folders: Vec<BackupFolder>,
    pub clips: Vec<BackupClip>,
}

pub fn has_snippet_variables(text: &str) -> bool {
    ["{date}", "{tarih}", "{time}", "{saat}", "{datetime}", "{uuid}"]
        .iter()
        .any(|p| text.contains(p))
}

/// Howard Hinnant's civil-from-days algorithm (UTC date/time without extra crates)
fn unix_to_ymd_hms(secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32, hh, mm, ss)
}

fn generate_uuid_v4() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let mut x = (nanos as u64) ^ ((nanos >> 64) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next_u64 = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let a = next_u64();
    let b = next_u64();
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (a >> 32) as u32,
        ((a >> 16) & 0xFFFF) as u16,
        (a & 0x0FFF) as u16,
        (((b >> 48) & 0x3FFF) | 0x8000) as u16,
        b & 0xFFFF_FFFF_FFFF
    )
}

pub fn expand_snippet_variables(text: &str) -> String {
    if !has_snippet_variables(text) {
        return text.to_string();
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d, hh, mm, ss) = unix_to_ymd_hms(secs);
    let date_str = format!("{:04}-{:02}-{:02}", y, m, d);
    let time_str = format!("{:02}:{:02}:{:02}", hh, mm, ss);
    let dt_str = format!("{} {}", date_str, time_str);

    let mut out = text
        .replace("{datetime}", &dt_str)
        .replace("{date}", &date_str)
        .replace("{tarih}", &date_str)
        .replace("{time}", &time_str)
        .replace("{saat}", &time_str);
    while out.contains("{uuid}") {
        out = out.replacen("{uuid}", &generate_uuid_v4(), 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dedup_and_retention_protects_pinned_and_folders() {
        let db = Database::open_in_memory().unwrap();
        let fid = db.create_folder("İş", "#4F8CFF").unwrap();

        let id1 = db
            .upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: "hello world".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "notepad.exe".into(),
                content_hash: "h1".into(),
            })
            .unwrap();

        let id1_dup = db
            .upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: "hello world".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "code.exe".into(),
                content_hash: "h1".into(),
            })
            .unwrap();
        assert_eq!(id1, id1_dup);
        assert!(db.toggle_pin(id1).unwrap());

        let id2 = db
            .upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: "in folder".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "chrome.exe".into(),
                content_hash: "h2".into(),
            })
            .unwrap();
        db.set_clip_folder(id2, Some(fid)).unwrap();

        for i in 0..5 {
            db.upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: format!("temp {}", i),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "app.exe".into(),
                content_hash: format!("htemp{}", i),
            })
            .unwrap();
        }

        db.enforce_retention(2, 0, None).unwrap();
        let all = db.query_clips("", FilterTab::All, 50, 0).unwrap();
        assert_eq!(all.len(), 4);
        assert!(all.iter().any(|c| c.id == id1 && c.pinned));
        assert!(all.iter().any(|c| c.id == id2 && c.folder_id == Some(fid)));
    }

    #[test]
    fn test_turkish_search_filters_and_folder_delete() {
        let db = Database::open_in_memory().unwrap();
        let fid = db.create_folder("Şablonlar", "#4F8CFF").unwrap();

        let id_tr = db
            .upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: "Türkçe karakter testi: ğüşıöç İĞÜŞÖÇ".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "notepad.exe".into(),
                content_hash: "tr1".into(),
            })
            .unwrap();
        db.set_clip_folder(id_tr, Some(fid)).unwrap();

        let _id_link = db
            .upsert_clip(NewClip {
                kind: ClipKind::Link,
                content_text: "https://www.rust-lang.org".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "chrome.exe".into(),
                content_hash: "lnk1".into(),
            })
            .unwrap();

        let found_tr = db.query_clips("ğüşıöç", FilterTab::All, 20, 0).unwrap();
        assert_eq!(found_tr.len(), 1);
        assert_eq!(found_tr[0].id, id_tr);

        let folder_items = db.query_clips("", FilterTab::Folder(fid), 20, 0).unwrap();
        assert_eq!(folder_items.len(), 1);

        let links = db.query_clips("", FilterTab::Link, 20, 0).unwrap();
        assert_eq!(links.len(), 1);

        // Deleting folder sets folder_id = NULL rather than deleting clip
        db.delete_folder(fid).unwrap();
        let all = db.query_clips("", FilterTab::All, 20, 0).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|c| c.folder_id.is_none()));

        let (total, pinned) = db.stats();
        assert_eq!(total, 2);
        assert_eq!(pinned, 0);

        db.update_clip_text(id_tr, "https://docs.rs", "hash_new").unwrap();
        let updated = db.query_clips("docs.rs", FilterTab::Link, 10, 0).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].id, id_tr);
    }

    #[test]
    fn test_detect_text_kind_and_preview() {
        assert_eq!(detect_text_kind("https://example.com/test"), ClipKind::Link);
        assert_eq!(detect_text_kind("fn main() {\n    println!(\"hi\");\n}"), ClipKind::Code);
        assert_eq!(detect_text_kind("Merhaba dünya"), ClipKind::Text);
        assert_eq!(make_preview_line("  satır 1 \n  satır 2  ", 50), "satır 1 satır 2");
    }

    #[test]
    fn test_fts5_search_like_fallback_and_pagination() {
        assert_eq!(
            build_fts_query("docs.rs"),
            Some("\"docs\"* AND \"rs\"*".to_string())
        );
        assert_eq!(build_fts_query("=>"), None);

        let db = Database::open_in_memory().unwrap();
        for i in 0..5 {
            db.upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: format!("pagination item {} 100% ready", i),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "Terminal".into(),
                content_hash: format!("p{}", i),
            })
            .unwrap();
        }

        // FTS5 prefix match
        let fts_hits = db.query_clips("paginat", FilterTab::All, 10, 0).unwrap();
        assert_eq!(fts_hits.len(), 5);

        // Mid-word substring fallback via LIKE
        let sub_hits = db.query_clips("gination", FilterTab::All, 10, 0).unwrap();
        assert_eq!(sub_hits.len(), 5);

        // Escaped wildcard '%' in LIKE fallback
        let pct_hits = db.query_clips("100%", FilterTab::All, 10, 0).unwrap();
        assert_eq!(pct_hits.len(), 5);
        let non_matching_pct = db.query_clips("999%", FilterTab::All, 10, 0).unwrap();
        assert!(non_matching_pct.is_empty());

        // Pagination (limit + 1 check)
        let page = db.query_clips("", FilterTab::All, 3, 0).unwrap();
        assert_eq!(page.len(), 3);
    }

    #[test]
    fn test_snippet_variables_and_backup_roundtrip() {
        let expanded = expand_snippet_variables("Tarih: {tarih}, Saat: {saat}, ID: {uuid}");
        assert!(!expanded.contains("{tarih}"));
        assert!(!expanded.contains("{saat}"));
        assert!(!expanded.contains("{uuid}"));
        assert_eq!(expanded.len(), "Tarih: YYYY-MM-DD, Saat: HH:MM:SS, ID: ".len() + 36);

        let db1 = Database::open_in_memory().unwrap();
        let fid = db1.create_folder("Şablonlar", "#4F8CFF").unwrap();
        let id = db1
            .upsert_clip(NewClip {
                kind: ClipKind::Text,
                content_text: "Bugün {tarih}".into(),
                html_data: None,
                rtf_data: None,
                image_path: None,
                image_width: 0,
                image_height: 0,
                file_paths: None,
                source_app: "memo".into(),
                content_hash: "snip1".into(),
            })
            .unwrap();
        db1.toggle_pin(id).unwrap();
        db1.set_clip_folder(id, Some(fid)).unwrap();

        let json = db1.export_backup().unwrap();
        let db2 = Database::open_in_memory().unwrap();
        let count = db2.import_backup(&json).unwrap();
        assert_eq!(count, 1);
        let imported = db2.query_clips("", FilterTab::Pinned, 10, 0).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].content_text, "Bugün {tarih}");
        assert!(imported[0].folder_id.is_some());
    }

    #[test]
    fn test_web_search_url_encode_and_voice_flag() {
        let u = web_search_url("şampiyon fenerbahçe & galatasaray");
        assert!(u.starts_with("https://www.google.com/search?q="));
        assert!(u.contains("%C5%9F")); // ş
        assert!(u.contains("%C3%A7")); // ç
        assert!(u.contains("%26")); // &
        assert!(!u.contains(' '));
    }
}
