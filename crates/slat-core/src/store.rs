use crate::model::{
    LayoutMode, SlatId, SlatState, SpaceContainer, SpaceId, SpaceState, WidthPreset, WorkspaceState,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Per-origin user preferences persisted in SQLite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SitePref {
    pub zoom_level: f64,
    pub shield_enabled: bool,
}

impl Default for SitePref {
    fn default() -> Self {
        Self {
            zoom_level: 0.0,
            shield_enabled: true,
        }
    }
}

/// Status of a persisted or active file download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DownloadStatus {
    InProgress,
    Completed,
    Failed,
    Canceled,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "canceled" => Self::Canceled,
            _ => Self::InProgress,
        }
    }
}

/// Persisted download record stored in SQLite (`downloads` table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRecord {
    pub download_id: u64,
    pub filename: String,
    pub url: String,
    pub path: Option<PathBuf>,
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
    pub status: DownloadStatus,
    pub error: Option<String>,
    pub started_at_epoch: i64,
}

/// History search hit ranked by FTS5 match + frecency.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryHit {
    pub url: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visit_epoch: i64,
    pub frecency: f64,
}

/// Persisted bookmark stored in SQLite (`bookmarks` + `bookmarks_fts` tables).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkRecord {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub folder: String,
    pub space_id: Option<SpaceId>,
    pub created_at: i64,
}

/// Parsed Omnibar input classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedInput {
    Command { name: String, args: String },
    Navigate(String),
}

/// Resolves Omnibar text into either a `:command` or a navigable URL / search query.
pub fn resolve_omnibar_input(input: &str, search_engine_template: &str) -> ResolvedInput {
    let trimmed = input.trim();
    if let Some(cmd_body) = trimmed.strip_prefix(':') {
        let mut parts = cmd_body.trim().splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_lowercase();
        let args = parts.next().unwrap_or("").trim().to_string();
        return ResolvedInput::Command { name, args };
    }

    if trimmed.is_empty() {
        return ResolvedInput::Navigate("about:blank".to_string());
    }

    if let Ok(parsed) = Url::parse(trimmed)
        && matches!(
            parsed.scheme(),
            "http" | "https" | "about" | "file" | "data"
        )
    {
        return ResolvedInput::Navigate(parsed.to_string());
    }

    // Hostname / localhost[:port][/path] heuristic (no whitespace).
    if !trimmed.contains(char::is_whitespace) {
        let host_part = trimmed.split('/').next().unwrap_or("");
        let host_no_port = host_part.split(':').next().unwrap_or("");
        let is_local = host_no_port.eq_ignore_ascii_case("localhost")
            || host_no_port == "127.0.0.1"
            || host_no_port.ends_with(".localhost")
            || host_no_port.ends_with(".test");
        let looks_like_domain = is_local
            || (host_no_port.contains('.')
                && !host_no_port.starts_with('.')
                && !host_no_port.ends_with('.'));
        if looks_like_domain {
            let scheme = if is_local { "http" } else { "https" };
            let candidate = format!("{scheme}://{trimmed}");
            if let Ok(parsed) = Url::parse(&candidate) {
                return ResolvedInput::Navigate(parsed.to_string());
            }
        }
    }

    let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
    let url = if search_engine_template.contains("{query}") {
        search_engine_template.replace("{query}", &encoded)
    } else {
        format!("{search_engine_template}{encoded}")
    };
    ResolvedInput::Navigate(url)
}

/// SQLite WAL + FTS5 persistence store (`~/Library/Application Support/slat/slat.db`).
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Returns the default database path `~/Library/Application Support/slat/slat.db`.
    pub fn default_db_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/slat/slat.db"))
    }

    /// Opens or creates the SQLite WAL database at `path`.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    /// Opens an in-memory database for unit tests and `--smoke`.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA temp_store = MEMORY;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS spaces (
                id INTEGER PRIMARY KEY,
                ord INTEGER NOT NULL,
                name TEXT NOT NULL,
                layout_mode TEXT NOT NULL,
                container_id TEXT,
                focused_slat_id INTEGER,
                strip_scroll_x REAL NOT NULL DEFAULT 0.0,
                tile_window_start INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS slats (
                id INTEGER PRIMARY KEY,
                space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
                ord INTEGER NOT NULL,
                url TEXT NOT NULL,
                title TEXT NOT NULL,
                width_preset TEXT NOT NULL,
                zoom_level REAL NOT NULL DEFAULT 0.0
            );

            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                visit_count INTEGER NOT NULL DEFAULT 1,
                last_visit_epoch INTEGER NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
                url,
                title,
                content='history',
                content_rowid='id'
            );

            CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
                INSERT INTO history_fts(rowid, url, title)
                VALUES (new.id, new.url, new.title);
            END;

            CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE ON history BEGIN
                INSERT INTO history_fts(history_fts, rowid, url, title)
                VALUES ('delete', old.id, old.url, old.title);
                INSERT INTO history_fts(rowid, url, title)
                VALUES (new.id, new.url, new.title);
            END;

            CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
                INSERT INTO history_fts(history_fts, rowid, url, title)
                VALUES ('delete', old.id, old.url, old.title);
            END;

            CREATE TABLE IF NOT EXISTS site_prefs (
                host TEXT PRIMARY KEY,
                zoom_level REAL NOT NULL DEFAULT 0.0,
                shield_enabled INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS downloads (
                download_id INTEGER PRIMARY KEY,
                filename TEXT NOT NULL,
                url TEXT NOT NULL,
                path TEXT,
                received_bytes INTEGER NOT NULL DEFAULT 0,
                total_bytes INTEGER,
                status TEXT NOT NULL,
                error TEXT,
                started_at_epoch INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                folder TEXT NOT NULL DEFAULT '',
                space_id INTEGER,
                created_at INTEGER NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS bookmarks_fts USING fts5(
                title,
                url,
                folder,
                content='bookmarks',
                content_rowid='id'
            );

            CREATE TRIGGER IF NOT EXISTS bookmarks_ai AFTER INSERT ON bookmarks BEGIN
                INSERT INTO bookmarks_fts(rowid, title, url, folder)
                VALUES (new.id, new.title, new.url, new.folder);
            END;

            CREATE TRIGGER IF NOT EXISTS bookmarks_au AFTER UPDATE ON bookmarks BEGIN
                INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
                VALUES ('delete', old.id, old.title, old.url, old.folder);
                INSERT INTO bookmarks_fts(rowid, title, url, folder)
                VALUES (new.id, new.title, new.url, new.folder);
            END;

            CREATE TRIGGER IF NOT EXISTS bookmarks_ad AFTER DELETE ON bookmarks BEGIN
                INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
                VALUES ('delete', old.id, old.title, old.url, old.folder);
            END;
            ",
        )?;
        self.ensure_spaces_container_column()?;
        Ok(())
    }

    fn ensure_spaces_container_column(&self) -> Result<(), StoreError> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(spaces)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        if !cols.iter().any(|c| c == "container_id") {
            self.conn
                .execute("ALTER TABLE spaces ADD COLUMN container_id TEXT", [])?;
        }
        Ok(())
    }

    /// Saves the full workspace Spaces and Slats atomically.
    pub fn save_workspace(&mut self, ws: &WorkspaceState) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM slats", [])?;
        tx.execute("DELETE FROM spaces", [])?;
        tx.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('active_space_id', ?1)",
            params![ws.active_space.0.to_string()],
        )?;

        {
            let mut insert_space = tx.prepare_cached(
                "INSERT INTO spaces (id, ord, name, layout_mode, container_id, focused_slat_id, strip_scroll_x, tile_window_start)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            let mut insert_slat = tx.prepare_cached(
                "INSERT INTO slats (id, space_id, ord, url, title, width_preset, zoom_level)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;

            for (space_ord, space) in ws.spaces.iter().enumerate() {
                let layout_str = match space.layout_mode {
                    LayoutMode::Strip => "strip",
                    LayoutMode::Tile => "tile",
                };
                insert_space.execute(params![
                    space.id.0 as i64,
                    space_ord as i64,
                    space.name,
                    layout_str,
                    space.container.isolated_id(),
                    space.focused_slat.map(|s| s.0 as i64),
                    space.strip_scroll_x as f64,
                    space.tile_window_start as i64,
                ])?;

                for (slat_ord, slat) in space.slats.iter().enumerate() {
                    let preset_str = match slat.width_preset {
                        WidthPreset::Half => "half",
                        WidthPreset::ThreeQuarter => "three_quarter",
                        WidthPreset::Full => "full",
                    };
                    insert_slat.execute(params![
                        slat.id.0 as i64,
                        space.id.0 as i64,
                        slat_ord as i64,
                        slat.url,
                        slat.title,
                        preset_str,
                        slat.zoom_level,
                    ])?;
                }
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// Loads persisted Spaces and Slats if any exist in the store.
    pub fn load_workspace(&self) -> Result<Option<WorkspaceState>, StoreError> {
        let mut space_stmt = self.conn.prepare_cached(
            "SELECT id, name, layout_mode, container_id, focused_slat_id, strip_scroll_x, tile_window_start
             FROM spaces ORDER BY ord ASC",
        )?;
        let space_rows = space_stmt.query_map([], |row| {
            let id = SpaceId(row.get::<_, i64>(0)? as u64);
            let name: String = row.get(1)?;
            let layout_str: String = row.get(2)?;
            let container_id: Option<String> = row.get(3)?;
            let focused: Option<i64> = row.get(4)?;
            let strip_scroll_x: f64 = row.get(5)?;
            let tile_window_start: i64 = row.get(6)?;
            let container = container_id
                .as_deref()
                .and_then(SpaceContainer::normalize_id)
                .map(SpaceContainer::Isolated)
                .unwrap_or(SpaceContainer::Shared);
            let mut space = SpaceState::new(id, name);
            space.layout_mode = if layout_str == "tile" {
                LayoutMode::Tile
            } else {
                LayoutMode::Strip
            };
            space.container = container;
            space.focused_slat = focused.map(|v| SlatId(v as u64));
            space.strip_scroll_x = strip_scroll_x as f32;
            space.tile_window_start = tile_window_start.max(0) as usize;
            Ok(space)
        })?;

        let mut spaces: Vec<SpaceState> = Vec::new();
        let mut space_idx_by_id: HashMap<SpaceId, usize> = HashMap::new();
        for row in space_rows {
            let space = row?;
            space_idx_by_id.insert(space.id, spaces.len());
            spaces.push(space);
        }

        if spaces.is_empty() {
            return Ok(None);
        }

        let mut slat_stmt = self.conn.prepare_cached(
            "SELECT space_id, id, url, title, width_preset, zoom_level
             FROM slats ORDER BY space_id ASC, ord ASC",
        )?;
        let slat_rows = slat_stmt.query_map([], |srow| {
            let space_id = SpaceId(srow.get::<_, i64>(0)? as u64);
            let sid = SlatId(srow.get::<_, i64>(1)? as u64);
            let url: String = srow.get(2)?;
            let title: String = srow.get(3)?;
            let preset_str: String = srow.get(4)?;
            let zoom_level: f64 = srow.get(5)?;
            let mut slat = SlatState::new(sid, url);
            slat.title = title;
            slat.width_preset = match preset_str.as_str() {
                "half" => WidthPreset::Half,
                "full" => WidthPreset::Full,
                _ => WidthPreset::ThreeQuarter,
            };
            slat.zoom_level = zoom_level;
            Ok((space_id, slat))
        })?;
        for row in slat_rows {
            let (space_id, slat) = row?;
            if let Some(&idx) = space_idx_by_id.get(&space_id) {
                spaces[idx].slats.push(slat);
            }
        }

        let mut meta_stmt = self
            .conn
            .prepare_cached("SELECT value FROM meta WHERE key = 'active_space_id'")?;
        let active_str: Option<String> = meta_stmt.query_row([], |row| row.get(0)).optional()?;
        let active_space = active_str.and_then(|s| s.parse::<u64>().ok()).map(SpaceId);

        Ok(Some(WorkspaceState::from_persisted(spaces, active_space)))
    }

    /// Records or increments a URL visit for FTS5 frecency autocomplete.
    pub fn record_visit(&self, url: &str, title: &str, now_epoch: i64) -> Result<(), StoreError> {
        let trimmed_url = url.trim();
        if trimmed_url.is_empty()
            || trimmed_url == "about:blank"
            || trimmed_url.starts_with("devtools://")
            || trimmed_url.starts_with("https://chrome-devtools-frontend.appspot.com/")
            || (trimmed_url.starts_with("http://127.0.0.1:") && trimmed_url.contains("/devtools/"))
        {
            return Ok(());
        }
        let display_title = if title.trim().is_empty() {
            trimmed_url
        } else {
            title.trim()
        };
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO history (url, title, visit_count, last_visit_epoch)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                visit_count = history.visit_count + 1,
                last_visit_epoch = MAX(history.last_visit_epoch, excluded.last_visit_epoch)",
        )?;
        stmt.execute(params![trimmed_url, display_title, now_epoch])?;
        Ok(())
    }

    /// Searches history via FTS5 prefix tokens (or recent entries when `query` is blank),
    /// ordered by frecency (`visit_count / (1.0 + age_days)`).
    pub fn search_history(
        &self,
        query: &str,
        now_epoch: i64,
        limit: usize,
    ) -> Result<Vec<HistoryHit>, StoreError> {
        let limit_i64 = (limit.max(1)) as i64;
        let fts_query = build_fts_prefix_query(query);

        let mut hits = Vec::with_capacity(limit.min(64));
        if fts_query.is_empty() {
            let mut stmt = self.conn.prepare_cached(
                "SELECT url, title, visit_count, last_visit_epoch,
                        (CAST(visit_count AS REAL) / (1.0 + MAX(0.0, CAST((?1 - last_visit_epoch) AS REAL)) / 86400.0)) AS frecency
                 FROM history
                 ORDER BY frecency DESC, last_visit_epoch DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![now_epoch, limit_i64], map_history_hit)?;
            for row in rows {
                hits.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare_cached(
                "SELECT h.url, h.title, h.visit_count, h.last_visit_epoch,
                        (CAST(h.visit_count AS REAL) / (1.0 + MAX(0.0, CAST((?1 - h.last_visit_epoch) AS REAL)) / 86400.0)) AS frecency
                 FROM history_fts
                 JOIN history h ON h.id = history_fts.rowid
                 WHERE history_fts MATCH ?2
                 ORDER BY frecency DESC, h.last_visit_epoch DESC
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![now_epoch, fts_query, limit_i64], map_history_hit)?;
            for row in rows {
                hits.push(row?);
            }
        }
        Ok(hits)
    }

    /// Deletes a single URL from history (and via trigger, `history_fts`).
    pub fn delete_history_url(&self, url: &str) -> Result<bool, StoreError> {
        let affected = self
            .conn
            .execute("DELETE FROM history WHERE url = ?1", params![url.trim()])?;
        Ok(affected > 0)
    }

    /// Clears all persisted history entries.
    pub fn clear_history(&self) -> Result<usize, StoreError> {
        let affected = self.conn.execute("DELETE FROM history", [])?;
        Ok(affected)
    }

    /// Inserts or updates a bookmark keyed by normalized URL.
    pub fn upsert_bookmark(
        &self,
        title: &str,
        url: &str,
        folder: &str,
        space_id: Option<SpaceId>,
        created_at: i64,
    ) -> Result<BookmarkRecord, StoreError> {
        let trimmed_url = url.trim();
        let display_title = if title.trim().is_empty() {
            trimmed_url
        } else {
            title.trim()
        };
        let clean_folder = folder.trim();
        {
            let mut stmt = self.conn.prepare_cached(
                "INSERT INTO bookmarks (title, url, folder, space_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(url) DO UPDATE SET
                    title = excluded.title,
                    folder = excluded.folder,
                    space_id = excluded.space_id",
            )?;
            stmt.execute(params![
                display_title,
                trimmed_url,
                clean_folder,
                space_id.map(|s| s.0 as i64),
                created_at
            ])?;
        }
        let mut select = self.conn.prepare_cached(
            "SELECT id, title, url, folder, space_id, created_at FROM bookmarks WHERE url = ?1",
        )?;
        select
            .query_row(params![trimmed_url], map_bookmark_record)
            .map_err(StoreError::from)
    }

    pub fn remove_bookmark_by_url(&self, url: &str) -> Result<bool, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM bookmarks WHERE url = ?1")?;
        let affected = stmt.execute(params![url.trim()])?;
        Ok(affected > 0)
    }

    pub fn remove_bookmark_by_id(&self, id: i64) -> Result<bool, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM bookmarks WHERE id = ?1")?;
        let affected = stmt.execute(params![id])?;
        Ok(affected > 0)
    }

    pub fn is_bookmarked(&self, url: &str) -> Result<bool, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM bookmarks WHERE url = ?1 LIMIT 1")?;
        let found: Option<i64> = stmt
            .query_row(params![url.trim()], |row| row.get(0))
            .optional()?;
        Ok(found.is_some())
    }

    pub fn list_bookmarks(&self, limit: usize) -> Result<Vec<BookmarkRecord>, StoreError> {
        let limit_i64 = (limit.max(1)) as i64;
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, url, folder, space_id, created_at
             FROM bookmarks
             ORDER BY created_at DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit_i64], map_bookmark_record)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Searches bookmarks via FTS5 prefix tokens (or recent entries when `query` is blank).
    pub fn search_bookmarks(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<BookmarkRecord>, StoreError> {
        let fts_query = build_fts_prefix_query(query);
        if fts_query.is_empty() {
            return self.list_bookmarks(limit);
        }
        let limit_i64 = (limit.max(1)) as i64;
        let mut stmt = self.conn.prepare_cached(
            "SELECT b.id, b.title, b.url, b.folder, b.space_id, b.created_at
             FROM bookmarks_fts
             JOIN bookmarks b ON b.id = bookmarks_fts.rowid
             WHERE bookmarks_fts MATCH ?1
             ORDER BY b.created_at DESC, b.id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts_query, limit_i64], map_bookmark_record)?;
        let mut out = Vec::with_capacity(limit.min(64));
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Exports all bookmarks in standard Netscape Bookmark HTML format.
    pub fn export_bookmarks_html(&self) -> Result<String, StoreError> {
        let items = self.list_bookmarks(10_000)?;
        let item_count = items.len();
        let mut by_folder: BTreeMap<String, Vec<BookmarkRecord>> = BTreeMap::new();
        for item in items {
            by_folder.entry(item.folder.clone()).or_default().push(item);
        }

        let mut out = String::with_capacity(256 + item_count * 128);
        out.push_str(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
             <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
             <TITLE>Bookmarks</TITLE>\n\
             <H1>Bookmarks</H1>\n\
             <DL><p>\n",
        );
        for (folder, records) in by_folder {
            if folder.is_empty() {
                for rec in records {
                    out.push_str("    <DT><A HREF=\"");
                    write_html_escaped(&mut out, &rec.url);
                    let _ = write!(out, "\" ADD_DATE=\"{}\">", rec.created_at);
                    write_html_escaped(&mut out, &rec.title);
                    out.push_str("</A>\n");
                }
            } else {
                out.push_str("    <DT><H3>");
                write_html_escaped(&mut out, &folder);
                out.push_str("</H3>\n    <DL><p>\n");
                for rec in records {
                    out.push_str("        <DT><A HREF=\"");
                    write_html_escaped(&mut out, &rec.url);
                    let _ = write!(out, "\" ADD_DATE=\"{}\">", rec.created_at);
                    write_html_escaped(&mut out, &rec.title);
                    out.push_str("</A>\n");
                }
                out.push_str("    </DL><p>\n");
            }
        }
        out.push_str("</DL><p>\n");
        Ok(out)
    }

    /// Imports bookmarks from Netscape Bookmark HTML (`<H3>` folders and `<A HREF="...">Title</A>`).
    pub fn import_bookmarks_html(&self, html: &str, now: i64) -> Result<usize, StoreError> {
        self.conn.execute_batch("SAVEPOINT import_bookmarks")?;
        let res = (|| -> Result<usize, StoreError> {
            let mut stmt = self.conn.prepare_cached(
                "INSERT INTO bookmarks (title, url, folder, space_id, created_at)
                 VALUES (?1, ?2, ?3, NULL, ?4)
                 ON CONFLICT(url) DO UPDATE SET
                    title = excluded.title,
                    folder = excluded.folder,
                    space_id = excluded.space_id",
            )?;

            let mut imported = 0_usize;
            let mut current_folder = String::new();
            let lower = html.to_ascii_lowercase();
            let mut cursor = 0_usize;

            while cursor < lower.len() {
                if let Some(rel) = lower[cursor..].find('<') {
                    let tag_start = cursor + rel;
                    let Some(rel_end) = lower[tag_start..].find('>') else {
                        break;
                    };
                    let tag_end = tag_start + rel_end;
                    let tag_lower = &lower[tag_start..=tag_end];
                    let tag_raw = &html[tag_start..=tag_end];

                    if tag_lower.starts_with("<h3") {
                        if let Some(close_rel) = lower[tag_end + 1..].find("</h3>") {
                            let name_raw = &html[tag_end + 1..tag_end + 1 + close_rel];
                            current_folder = html_unescape(name_raw.trim()).into_owned();
                            cursor = tag_end + 1 + close_rel + 5;
                            continue;
                        }
                    } else if tag_lower.starts_with("</dl>") {
                        current_folder.clear();
                    } else if tag_lower.starts_with("<a ")
                        && let Some(href) = extract_html_attr(tag_raw, tag_lower, "href=")
                        && let Some(close_rel) = lower[tag_end + 1..].find("</a>")
                    {
                        let title_raw = &html[tag_end + 1..tag_end + 1 + close_rel];
                        let url = html_unescape(href.trim());
                        let trimmed_url = url.trim();
                        if !trimmed_url.is_empty()
                            && (trimmed_url.starts_with("http://")
                                || trimmed_url.starts_with("https://"))
                        {
                            let title = html_unescape(title_raw.trim());
                            let display_title = if title.trim().is_empty() {
                                trimmed_url
                            } else {
                                title.trim()
                            };
                            stmt.execute(params![
                                display_title,
                                trimmed_url,
                                current_folder.trim(),
                                now,
                            ])?;
                            imported += 1;
                        }
                        cursor = tag_end + 1 + close_rel + 4;
                        continue;
                    }
                    cursor = tag_end + 1;
                } else {
                    break;
                }
            }
            Ok(imported)
        })();

        match res {
            Ok(imported) => {
                self.conn
                    .execute_batch("RELEASE SAVEPOINT import_bookmarks")?;
                Ok(imported)
            }
            Err(err) => {
                let _ = self.conn.execute_batch(
                    "ROLLBACK TO SAVEPOINT import_bookmarks; RELEASE SAVEPOINT import_bookmarks;",
                );
                Err(err)
            }
        }
    }

    /// Reads per-host preferences, returning defaults if none are stored.
    pub fn get_site_pref(&self, host: &str) -> Result<SitePref, StoreError> {
        let normalized = lowercase_ascii_cow(host.trim());
        let mut stmt = self
            .conn
            .prepare_cached("SELECT zoom_level, shield_enabled FROM site_prefs WHERE host = ?1")?;
        let pref = stmt
            .query_row(params![normalized.as_ref()], |row| {
                let zoom_level: f64 = row.get(0)?;
                let shield_int: i64 = row.get(1)?;
                Ok(SitePref {
                    zoom_level,
                    shield_enabled: shield_int != 0,
                })
            })
            .optional()?;
        Ok(pref.unwrap_or_default())
    }

    /// Upserts per-host zoom level and shield toggle.
    pub fn set_site_pref(&self, host: &str, pref: SitePref) -> Result<(), StoreError> {
        let normalized = lowercase_ascii_cow(host.trim());
        if normalized.is_empty() {
            return Ok(());
        }
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO site_prefs (host, zoom_level, shield_enabled)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(host) DO UPDATE SET
                zoom_level = excluded.zoom_level,
                shield_enabled = excluded.shield_enabled",
        )?;
        stmt.execute(params![
            normalized.as_ref(),
            pref.zoom_level,
            i64::from(pref.shield_enabled)
        ])?;
        Ok(())
    }

    /// Inserts or updates a download record in the persistent downloads table.
    pub fn upsert_download(&self, rec: &DownloadRecord) -> Result<(), StoreError> {
        let path_str = rec.path.as_ref().map(|p| p.to_string_lossy().to_string());
        self.conn.execute(
            "INSERT INTO downloads (
                download_id, filename, url, path, received_bytes, total_bytes, status, error, started_at_epoch
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(download_id) DO UPDATE SET
                filename = excluded.filename,
                url = excluded.url,
                path = COALESCE(excluded.path, downloads.path),
                received_bytes = excluded.received_bytes,
                total_bytes = COALESCE(excluded.total_bytes, downloads.total_bytes),
                status = excluded.status,
                error = excluded.error",
            params![
                rec.download_id as i64,
                rec.filename,
                rec.url,
                path_str,
                rec.received_bytes as i64,
                rec.total_bytes.map(|t| t as i64),
                rec.status.as_str(),
                rec.error,
                rec.started_at_epoch,
            ],
        )?;
        Ok(())
    }

    /// Lists up to `limit` most recent downloads ordered newest-first.
    pub fn list_downloads(&self, limit: usize) -> Result<Vec<DownloadRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT download_id, filename, url, path, received_bytes, total_bytes, status, error, started_at_epoch
             FROM downloads
             ORDER BY started_at_epoch DESC, download_id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![(limit.max(1)) as i64], |row| {
            let id: i64 = row.get(0)?;
            let path_opt: Option<String> = row.get(3)?;
            let received: i64 = row.get(4)?;
            let total_opt: Option<i64> = row.get(5)?;
            let status_str: String = row.get(6)?;
            Ok(DownloadRecord {
                download_id: id.max(0) as u64,
                filename: row.get(1)?,
                url: row.get(2)?,
                path: path_opt.map(PathBuf::from),
                received_bytes: received.max(0) as u64,
                total_bytes: total_opt.map(|t| t.max(0) as u64),
                status: DownloadStatus::from_db(&status_str),
                error: row.get(7)?,
                started_at_epoch: row.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Deletes a single persisted download entry by ID.
    pub fn delete_download(&self, download_id: u64) -> Result<bool, StoreError> {
        let affected = self.conn.execute(
            "DELETE FROM downloads WHERE download_id = ?1",
            params![download_id as i64],
        )?;
        Ok(affected > 0)
    }

    /// Deletes all finished (completed, failed, or canceled) downloads, keeping in-progress items.
    pub fn clear_completed_downloads(&self) -> Result<usize, StoreError> {
        let affected = self
            .conn
            .execute("DELETE FROM downloads WHERE status != 'in_progress'", [])?;
        Ok(affected)
    }
}

fn lowercase_ascii_cow(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

fn build_fts_prefix_query(query: &str) -> String {
    let mut out = String::new();
    for tok in query.split_whitespace() {
        let start_len = out.len();
        if !out.is_empty() {
            out.push_str(" AND ");
        }
        out.push('"');
        let content_start = out.len();
        for c in tok.chars() {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                out.push(c);
            }
        }
        if out.len() == content_start {
            out.truncate(start_len);
        } else {
            out.push_str("\"*");
        }
    }
    out
}

fn map_history_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryHit> {
    Ok(HistoryHit {
        url: row.get(0)?,
        title: row.get(1)?,
        visit_count: row.get(2)?,
        last_visit_epoch: row.get(3)?,
        frecency: row.get(4)?,
    })
}

fn map_bookmark_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<BookmarkRecord> {
    let raw_space: Option<i64> = row.get(4)?;
    Ok(BookmarkRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        url: row.get(2)?,
        folder: row.get(3)?,
        space_id: raw_space.and_then(|v| u64::try_from(v).ok()).map(SpaceId),
        created_at: row.get(5)?,
    })
}

fn write_html_escaped(out: &mut String, raw: &str) {
    let bytes = raw.as_bytes();
    let mut last = 0;
    for (idx, &b) in bytes.iter().enumerate() {
        let esc = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            _ => continue,
        };
        if last < idx {
            out.push_str(&raw[last..idx]);
        }
        out.push_str(esc);
        last = idx + 1;
    }
    if last < raw.len() {
        out.push_str(&raw[last..]);
    }
}

fn html_unescape(raw: &str) -> Cow<'_, str> {
    if !raw.as_bytes().contains(&b'&') {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(
        raw.replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

fn extract_html_attr<'a>(tag: &'a str, tag_lower: &str, needle_lower: &str) -> Option<&'a str> {
    let pos = tag_lower.find(needle_lower)?;
    let rest = tag[pos + needle_lower.len()..].trim_start();
    if let Some(after_q) = rest.strip_prefix('"') {
        let end = after_q.find('"')?;
        Some(&after_q[..end])
    } else if let Some(after_q) = rest.strip_prefix('\'') {
        let end = after_q.find('\'')?;
        Some(&after_q[..end])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sqlite_store_round_trip_and_frecency_ranking() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("slat.db");

        let mut ws = WorkspaceState::new_with_initial_slat("https://rust-lang.org");
        let s2 = ws.create_space("Work");
        ws.set_space_container(s2, SpaceContainer::Isolated("work".to_string()));
        ws.toggle_layout_mode();
        let slat_b = ws.open_slat_adjacent(Some(s2), "https://github.com/anomalyco/rune", true);
        ws.slat_mut(slat_b).unwrap().width_preset = WidthPreset::Full;
        ws.slat_mut(slat_b).unwrap().title = "Rune UI".to_string();

        {
            let mut store = Store::open(&db_path).unwrap();
            store.save_workspace(&ws).unwrap();
            store
                .set_site_pref(
                    "github.com",
                    SitePref {
                        zoom_level: 1.5,
                        shield_enabled: false,
                    },
                )
                .unwrap();

            let now = 1_766_000_000;
            store
                .record_visit("https://old.example.com", "Rust Old Docs", now - 86400 * 30)
                .unwrap();
            for _ in 0..5 {
                store
                    .record_visit("https://doc.rust-lang.org", "Rust Book", now)
                    .unwrap();
            }

            let hits = store.search_history("rust", now, 10).unwrap();
            assert_eq!(hits.len(), 2);
            assert_eq!(hits[0].url, "https://doc.rust-lang.org");
        }

        // Re-open from disk and verify exact state restore.
        let store2 = Store::open(&db_path).unwrap();
        let restored = store2
            .load_workspace()
            .unwrap()
            .expect("workspace restored");
        assert_eq!(restored.spaces.len(), 2);
        assert_eq!(restored.active_space, s2);
        assert_eq!(
            restored.space(s2).unwrap().container,
            SpaceContainer::Isolated("work".to_string())
        );
        assert_eq!(restored.space(s2).unwrap().layout_mode, LayoutMode::Tile);
        assert_eq!(
            restored.slat(slat_b).unwrap().1.width_preset,
            WidthPreset::Full
        );
        assert_eq!(restored.slat(slat_b).unwrap().1.title, "Rune UI");

        let pref = store2.get_site_pref("github.com").unwrap();
        assert!(!pref.shield_enabled);
        assert!((pref.zoom_level - 1.5).abs() < 1e-6);
    }

    #[test]
    fn migrates_legacy_spaces_table_without_container_column() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("legacy.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "
                CREATE TABLE spaces (
                    id INTEGER PRIMARY KEY,
                    ord INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    layout_mode TEXT NOT NULL,
                    focused_slat_id INTEGER,
                    strip_scroll_x REAL NOT NULL DEFAULT 0.0,
                    tile_window_start INTEGER NOT NULL DEFAULT 0
                );
                INSERT INTO spaces (id, ord, name, layout_mode) VALUES (1, 0, 'Main', 'strip');
                ",
            )
            .unwrap();
        }
        let store = Store::open(&db_path).unwrap();
        let ws = store.load_workspace().unwrap().expect("migrated workspace");
        assert_eq!(ws.spaces.len(), 1);
        assert_eq!(ws.spaces[0].container, SpaceContainer::Shared);
    }

    #[test]
    fn omnibar_url_resolver_handles_commands_local_hosts_domains_and_queries() {
        let tmpl = "https://duckduckgo.com/?q={query}";
        assert_eq!(
            resolve_omnibar_input(":space new Dev", tmpl),
            ResolvedInput::Command {
                name: "space".to_string(),
                args: "new Dev".to_string()
            }
        );
        assert_eq!(
            resolve_omnibar_input("localhost:3000/app", tmpl),
            ResolvedInput::Navigate("http://localhost:3000/app".to_string())
        );
        assert_eq!(
            resolve_omnibar_input("example.com/docs", tmpl),
            ResolvedInput::Navigate("https://example.com/docs".to_string())
        );
        assert_eq!(
            resolve_omnibar_input("rust edition 2024", tmpl),
            ResolvedInput::Navigate("https://duckduckgo.com/?q=rust+edition+2024".to_string())
        );
    }

    #[test]
    fn downloads_store_round_trip_and_clear_completed() {
        let store = Store::open_in_memory().unwrap();
        let active = DownloadRecord {
            download_id: 1,
            filename: "iso.tar.zst".into(),
            url: "https://example.org/iso.tar.zst".into(),
            path: None,
            received_bytes: 512,
            total_bytes: Some(4096),
            status: DownloadStatus::InProgress,
            error: None,
            started_at_epoch: 100,
        };
        let done = DownloadRecord {
            download_id: 2,
            filename: "notes.pdf".into(),
            url: "https://example.org/notes.pdf".into(),
            path: Some(PathBuf::from("/tmp/Downloads/notes.pdf")),
            received_bytes: 2048,
            total_bytes: Some(2048),
            status: DownloadStatus::Completed,
            error: None,
            started_at_epoch: 200,
        };
        store.upsert_download(&active).unwrap();
        store.upsert_download(&done).unwrap();

        let listed = store.list_downloads(50).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].download_id, 2);
        assert_eq!(listed[1].download_id, 1);

        let cleared = store.clear_completed_downloads().unwrap();
        assert_eq!(cleared, 1);
        let remaining = store.list_downloads(50).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].download_id, 1);

        assert!(store.delete_download(1).unwrap());
        assert!(store.list_downloads(50).unwrap().is_empty());
    }

    #[test]
    fn bookmarks_store_crud_fts_and_html_round_trip() {
        let store = Store::open_in_memory().unwrap();
        let b1 = store
            .upsert_bookmark("Rust Lang", "https://www.rust-lang.org", "Dev", None, 100)
            .unwrap();
        let b2 = store
            .upsert_bookmark(
                "Rune Docs & Guide",
                "https://github.com/anomalyco/rune",
                "",
                Some(SpaceId(2)),
                200,
            )
            .unwrap();
        assert_ne!(b1.id, b2.id);
        assert!(store.is_bookmarked("https://www.rust-lang.org").unwrap());

        let all = store.list_bookmarks(50).unwrap();
        assert_eq!(all.len(), 2);

        let hits = store.search_bookmarks("rune", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Rune Docs & Guide");

        let html = store.export_bookmarks_html().unwrap();
        assert!(html.contains("<H3>Dev</H3>"));
        assert!(html.contains("Rune Docs &amp; Guide"));

        let imported_store = Store::open_in_memory().unwrap();
        let count = imported_store.import_bookmarks_html(&html, 500).unwrap();
        assert_eq!(count, 2);
        let dev_hits = imported_store.search_bookmarks("Dev", 20).unwrap();
        assert_eq!(dev_hits.len(), 1);
        assert_eq!(dev_hits[0].folder, "Dev");
        assert!(
            imported_store
                .remove_bookmark_by_url("https://www.rust-lang.org")
                .unwrap()
        );
        assert!(
            !imported_store
                .is_bookmarked("https://www.rust-lang.org")
                .unwrap()
        );
    }

    #[test]
    fn history_delete_and_clear() {
        let store = Store::open_in_memory().unwrap();
        store
            .record_visit("https://example.org", "Example", 100)
            .unwrap();
        store
            .record_visit("https://docs.rs", "Docs.rs", 200)
            .unwrap();
        assert_eq!(store.search_history("", 300, 10).unwrap().len(), 2);

        assert!(store.delete_history_url("https://example.org").unwrap());
        let left = store.search_history("", 300, 10).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].url, "https://docs.rs");

        assert_eq!(store.clear_history().unwrap(), 1);
        assert!(store.search_history("", 300, 10).unwrap().is_empty());
    }

    #[test]
    fn bookmarks_html_round_trip_pbt() {
        use std::collections::HashMap;
        use tear_pbt::r#gen as pbt_gen;
        use tear_pbt::prelude::*;

        let safe_char = pbt_gen::one_of([
            pbt_gen::char_range('a'..='z'),
            pbt_gen::char_range('A'..='Z'),
            pbt_gen::char_range('0'..='9'),
            pbt_gen::constant(' '),
            pbt_gen::constant('&'),
            pbt_gen::constant('<'),
            pbt_gen::constant('>'),
            pbt_gen::constant('"'),
            pbt_gen::constant('\''),
            pbt_gen::constant('/'),
            pbt_gen::constant('-'),
        ]);
        let title_gen = pbt_gen::string_of(safe_char.clone(), 0..=18);
        let folder_gen = pbt_gen::one_of([
            pbt_gen::constant(String::new()),
            pbt_gen::string_of(safe_char, 1..=12),
        ]);
        let slug_gen = pbt_gen::string_of(pbt_gen::char_range('a'..='h'), 1..=6);
        let row_gen = pbt_gen::tuple((title_gen, slug_gen, folder_gen));

        property(pbt_gen::vec(row_gen, 0..=8), |_cx, entries| {
            let store = Store::open_in_memory().expect("open_in_memory");
            let mut expected: HashMap<String, (String, String)> = HashMap::new();

            for (idx, (title, slug, folder)) in entries.into_iter().enumerate() {
                let url = format!("https://example.org/{slug}");
                let trimmed_title = title.trim();
                let exp_title = if trimmed_title.is_empty() {
                    url.clone()
                } else {
                    trimmed_title.to_string()
                };
                let exp_folder = folder.trim().to_string();
                store
                    .upsert_bookmark(&title, &url, &folder, None, (idx as i64) + 100)
                    .expect("upsert_bookmark");
                expected.insert(url, (exp_title, exp_folder));
            }

            let html = store
                .export_bookmarks_html()
                .expect("export_bookmarks_html");
            let imported = Store::open_in_memory().expect("open_in_memory");
            let count = imported
                .import_bookmarks_html(&html, 1000)
                .expect("import_bookmarks_html");
            prop_assert_eq!(count, expected.len());

            let actual = imported.list_bookmarks(500).expect("list_bookmarks");
            prop_assert_eq!(actual.len(), expected.len());
            for rec in actual {
                let exp = expected.get(&rec.url).expect("exported URL present");
                prop_assert_eq!(&rec.title, &exp.0);
                prop_assert_eq!(&rec.folder, &exp.1);
            }
        })
        .check();
    }

    #[test]
    fn fts5_search_never_errors_on_arbitrary_queries_pbt() {
        use tear_pbt::r#gen as pbt_gen;
        use tear_pbt::prelude::*;

        let store = Store::open_in_memory().expect("open_in_memory");
        store
            .upsert_bookmark("Rust Docs", "https://docs.rs/slat", "Dev", None, 100)
            .unwrap();
        store
            .record_visit("https://github.com/anomalyco/rune", "Rune UI", 200)
            .unwrap();

        let query_char = pbt_gen::one_of([
            pbt_gen::char_range('a'..='z'),
            pbt_gen::char_range('A'..='Z'),
            pbt_gen::char_range('0'..='9'),
            pbt_gen::constant(' '),
            pbt_gen::constant('"'),
            pbt_gen::constant('*'),
            pbt_gen::constant(':'),
            pbt_gen::constant('-'),
            pbt_gen::constant('_'),
            pbt_gen::constant('('),
            pbt_gen::constant(')'),
            pbt_gen::constant('/'),
            pbt_gen::constant('\\'),
            pbt_gen::constant('\''),
        ]);
        let query_gen = pbt_gen::string_of(query_char, 0..=40);

        property(query_gen, |_cx, q| {
            prop_assert!(store.search_bookmarks(&q, 20).is_ok());
            prop_assert!(store.search_history(&q, 500, 20).is_ok());
        })
        .check();
    }
}
