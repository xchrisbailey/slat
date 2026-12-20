use crate::model::{
    LayoutMode, SlatId, SlatState, SpaceContainer, SpaceId, SpaceState, WidthPreset, WorkspaceState,
};
use rusqlite::{Connection, OptionalExtension, params};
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

        for (space_ord, space) in ws.spaces.iter().enumerate() {
            let layout_str = match space.layout_mode {
                LayoutMode::Strip => "strip",
                LayoutMode::Tile => "tile",
            };
            tx.execute(
                "INSERT INTO spaces (id, ord, name, layout_mode, container_id, focused_slat_id, strip_scroll_x, tile_window_start)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    space.id.0 as i64,
                    space_ord as i64,
                    space.name,
                    layout_str,
                    space.container.isolated_id(),
                    space.focused_slat.map(|s| s.0 as i64),
                    space.strip_scroll_x as f64,
                    space.tile_window_start as i64,
                ],
            )?;

            for (slat_ord, slat) in space.slats.iter().enumerate() {
                let preset_str = match slat.width_preset {
                    WidthPreset::Half => "half",
                    WidthPreset::ThreeQuarter => "three_quarter",
                    WidthPreset::Full => "full",
                };
                tx.execute(
                    "INSERT INTO slats (id, space_id, ord, url, title, width_preset, zoom_level)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        slat.id.0 as i64,
                        space.id.0 as i64,
                        slat_ord as i64,
                        slat.url,
                        slat.title,
                        preset_str,
                        slat.zoom_level,
                    ],
                )?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// Loads persisted Spaces and Slats if any exist in the store.
    pub fn load_workspace(&self) -> Result<Option<WorkspaceState>, StoreError> {
        let mut space_stmt = self.conn.prepare(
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
            Ok((
                id,
                name,
                if layout_str == "tile" {
                    LayoutMode::Tile
                } else {
                    LayoutMode::Strip
                },
                container,
                focused.map(|v| SlatId(v as u64)),
                strip_scroll_x as f32,
                tile_window_start.max(0) as usize,
            ))
        })?;

        let mut spaces: Vec<SpaceState> = Vec::new();
        for row in space_rows {
            let (id, name, layout_mode, container, focused_slat, strip_scroll_x, tile_window_start) =
                row?;
            let mut slat_stmt = self.conn.prepare(
                "SELECT id, url, title, width_preset, zoom_level
                 FROM slats WHERE space_id = ?1 ORDER BY ord ASC",
            )?;
            let slat_rows = slat_stmt.query_map(params![id.0 as i64], |srow| {
                let sid = SlatId(srow.get::<_, i64>(0)? as u64);
                let url: String = srow.get(1)?;
                let title: String = srow.get(2)?;
                let preset_str: String = srow.get(3)?;
                let zoom_level: f64 = srow.get(4)?;
                let mut slat = SlatState::new(sid, url);
                slat.title = title;
                slat.width_preset = match preset_str.as_str() {
                    "half" => WidthPreset::Half,
                    "full" => WidthPreset::Full,
                    _ => WidthPreset::ThreeQuarter,
                };
                slat.zoom_level = zoom_level;
                Ok(slat)
            })?;
            let mut slats = Vec::new();
            for slat in slat_rows {
                slats.push(slat?);
            }
            let mut space = SpaceState::new(id, name);
            space.layout_mode = layout_mode;
            space.container = container;
            space.slats = slats;
            space.focused_slat = focused_slat;
            space.strip_scroll_x = strip_scroll_x;
            space.tile_window_start = tile_window_start;
            spaces.push(space);
        }

        if spaces.is_empty() {
            return Ok(None);
        }

        let active_str: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'active_space_id'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let active_space = active_str.and_then(|s| s.parse::<u64>().ok()).map(SpaceId);

        Ok(Some(WorkspaceState::from_persisted(spaces, active_space)))
    }

    /// Records or increments a URL visit for FTS5 frecency autocomplete.
    pub fn record_visit(&self, url: &str, title: &str, now_epoch: i64) -> Result<(), StoreError> {
        let trimmed_url = url.trim();
        if trimmed_url.is_empty() || trimmed_url == "about:blank" {
            return Ok(());
        }
        let display_title = if title.trim().is_empty() {
            trimmed_url
        } else {
            title.trim()
        };
        self.conn.execute(
            "INSERT INTO history (url, title, visit_count, last_visit_epoch)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                visit_count = history.visit_count + 1,
                last_visit_epoch = MAX(history.last_visit_epoch, excluded.last_visit_epoch)",
            params![trimmed_url, display_title, now_epoch],
        )?;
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
        let tokens: Vec<String> = query
            .split_whitespace()
            .filter_map(|tok| {
                let cleaned: String = tok
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                if cleaned.is_empty() {
                    None
                } else {
                    Some(format!("\"{cleaned}\"*"))
                }
            })
            .collect();

        let mut hits = Vec::new();
        if tokens.is_empty() {
            let mut stmt = self.conn.prepare(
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
            let fts_query = tokens.join(" AND ");
            let mut stmt = self.conn.prepare(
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

    /// Reads per-host preferences, returning defaults if none are stored.
    pub fn get_site_pref(&self, host: &str) -> Result<SitePref, StoreError> {
        let normalized = host.trim().to_ascii_lowercase();
        let pref = self
            .conn
            .query_row(
                "SELECT zoom_level, shield_enabled FROM site_prefs WHERE host = ?1",
                params![normalized],
                |row| {
                    let zoom_level: f64 = row.get(0)?;
                    let shield_int: i64 = row.get(1)?;
                    Ok(SitePref {
                        zoom_level,
                        shield_enabled: shield_int != 0,
                    })
                },
            )
            .optional()?;
        Ok(pref.unwrap_or_default())
    }

    /// Upserts per-host zoom level and shield toggle.
    pub fn set_site_pref(&self, host: &str, pref: SitePref) -> Result<(), StoreError> {
        let normalized = host.trim().to_ascii_lowercase();
        if normalized.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO site_prefs (host, zoom_level, shield_enabled)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(host) DO UPDATE SET
                zoom_level = excluded.zoom_level,
                shield_enabled = excluded.shield_enabled",
            params![normalized, pref.zoom_level, i64::from(pref.shield_enabled)],
        )?;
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

fn map_history_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryHit> {
    Ok(HistoryHit {
        url: row.get(0)?,
        title: row.get(1)?,
        visit_count: row.get(2)?,
        last_visit_epoch: row.get(3)?,
        frecency: row.get(4)?,
    })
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
}
