//! Pure-Rust GitHub Releases auto-updater for macOS (`#![forbid(unsafe_code)]`).
//!
//! Reuses the signed, notarized `.dmg` and companion `.sha256` assets published by
//! `.github/workflows/release.yml` on `xchrisbailey/slat`. Before swapping the installed
//! `Slat.app` bundle, this module verifies:
//! 1. SHA-256 checksum of the downloaded `.dmg` matches the release `.sha256` asset.
//! 2. `codesign --verify --deep --strict` passes on the staged `Slat.app`.
//! 3. Both `Slat.app` (`dev.slat.browser`) and `Slat Engine.app` (`dev.slat.engine`) are signed
//!    with `Developer ID Application:` for Team ID `5U2B7W5F39` with the hardened runtime.
//! 4. `spctl --assess --type execute` accepts the staged bundle.
//! 5. `Contents/Info.plist` `CFBundleShortVersionString` matches the release version.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_RELEASES_API_URL: &str =
    "https://api.github.com/repos/xchrisbailey/slat/releases?per_page=20";
pub const EXPECTED_TEAM_ID: &str = "5U2B7W5F39";
pub const EXPECTED_BUNDLE_ID: &str = "dev.slat.browser";
pub const EXPECTED_ENGINE_BUNDLE_ID: &str = "dev.slat.engine";

const CURL_BIN: &str = "/usr/bin/curl";
const SHASUM_BIN: &str = "/usr/bin/shasum";
const HDIUTIL_BIN: &str = "/usr/bin/hdiutil";
const DITTO_BIN: &str = "/usr/bin/ditto";
const CODESIGN_BIN: &str = "/usr/bin/codesign";
const SPCTL_BIN: &str = "/usr/sbin/spctl";
const PLIST_BUDDY_BIN: &str = "/usr/libexec/PlistBuddy";
const SHELL_BIN: &str = "/bin/sh";

/// Parsed SemVer 2.0.0 version (major.minor.patch[-prerelease]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    /// Parses a version string such as `"0.1.0"`, `"v0.2.0"`, or `"v0.2.0-beta.1"`.
    /// Strips any optional leading `v`/`V` and ignores `+build` metadata for ordering.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let stripped = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let without_build = stripped.split('+').next()?;
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.is_empty() => {
                // Reject empty dot-separated prerelease identifiers.
                if p.split('.').any(str::is_empty) {
                    return None;
                }
                (c, Some(p.to_string()))
            }
            Some(_) => return None,
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

fn cmp_prerelease(a: &str, b: &str) -> Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(pa), Some(pb)) => {
                let a_num = pa
                    .bytes()
                    .all(|c| c.is_ascii_digit())
                    .then(|| pa.parse::<u64>().ok())
                    .flatten();
                let b_num = pb
                    .bytes()
                    .all(|c| c.is_ascii_digit())
                    .then(|| pb.parse::<u64>().ok())
                    .flatten();
                let ord = match (a_num, b_num) {
                    (Some(na), Some(nb)) => na.cmp(&nb),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => pa.cmp(pb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => cmp_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Subset of the GitHub Releases REST API response.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<GitHubAsset>,
}

/// Subset of a GitHub Release asset entry.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GitHubAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// Verified candidate release metadata surfaced in the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRelease {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub dmg_name: String,
    pub dmg_url: String,
    pub sha256_url: String,
    pub dmg_size_bytes: u64,
    pub notes: String,
}

/// Current lifecycle state of the in-app updater.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        checked_at_epoch: i64,
    },
    Available(UpdateRelease),
    Downloading {
        release: UpdateRelease,
        progress_pct: Option<u8>,
    },
    Verifying {
        release: UpdateRelease,
    },
    Installing {
        release: UpdateRelease,
    },
    Error(String),
}

impl UpdateState {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking
                | Self::Downloading { .. }
                | Self::Verifying { .. }
                | Self::Installing { .. }
        )
    }

    pub fn available_release(&self) -> Option<&UpdateRelease> {
        match self {
            Self::Available(rel) => Some(rel),
            _ => None,
        }
    }
}

/// Paths prepared on disk for atomic swap and rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdate {
    pub target_app: PathBuf,
    pub staged_app: PathBuf,
    pub backup_app: PathBuf,
}

/// Progress updates reported by `download_and_stage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateProgress {
    Downloading(Option<u8>),
    Verifying,
}

/// Events delivered from background updater tasks back to `SlatApp`.
#[derive(Debug, Clone)]
pub enum UpdateUiEvent {
    CheckFinished {
        result: Result<Option<UpdateRelease>, String>,
        manual: bool,
    },
    Progress {
        release: UpdateRelease,
        progress: UpdateProgress,
    },
    Staged {
        release: UpdateRelease,
        staged: StagedUpdate,
    },
    InstallFailed(String),
}

/// Returns the expected DMG filename suffix for the current CPU architecture.
pub fn current_arch_suffix() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "-arm64.dmg"
    } else if cfg!(target_arch = "x86_64") {
        "-x86_64.dmg"
    } else {
        "-unknown.dmg"
    }
}

fn is_allowed_download_url(url: &str) -> bool {
    url.starts_with("https://")
}

fn is_allowed_api_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://127.0.0.1")
}

/// Selects the highest SemVer non-draft release newer than `current_version` that carries both
/// a matching architecture `.dmg` and companion `.sha256` asset over HTTPS.
pub fn select_newer_release(
    current_version: &str,
    arch_suffix: &str,
    releases: &[GitHubRelease],
) -> Option<UpdateRelease> {
    let current = SemVer::parse(current_version)?;
    let mut best: Option<(SemVer, UpdateRelease)> = None;

    for rel in releases {
        if rel.draft {
            continue;
        }
        let Some(ver) = SemVer::parse(&rel.tag_name) else {
            continue;
        };
        if ver <= current {
            continue;
        }
        let Some(dmg) = rel.assets.iter().find(|a| {
            a.name.starts_with("Slat-")
                && a.name.ends_with(arch_suffix)
                && is_allowed_download_url(&a.browser_download_url)
        }) else {
            continue;
        };
        let sha_name = format!("{}.sha256", dmg.name);
        let Some(sha) = rel
            .assets
            .iter()
            .find(|a| a.name == sha_name && is_allowed_download_url(&a.browser_download_url))
        else {
            continue;
        };

        let normalized_version = rel
            .tag_name
            .trim()
            .strip_prefix('v')
            .or_else(|| rel.tag_name.trim().strip_prefix('V'))
            .unwrap_or(rel.tag_name.trim())
            .to_string();

        let candidate = UpdateRelease {
            version: normalized_version,
            tag_name: rel.tag_name.clone(),
            html_url: rel.html_url.clone(),
            dmg_name: dmg.name.clone(),
            dmg_url: dmg.browser_download_url.clone(),
            sha256_url: sha.browser_download_url.clone(),
            dmg_size_bytes: dmg.size,
            notes: rel.body.clone().unwrap_or_default(),
        };

        match &best {
            Some((best_ver, _)) if &ver <= best_ver => {}
            _ => best = Some((ver, candidate)),
        }
    }

    best.map(|(_, rel)| rel)
}

/// Parses a `shasum -a 256` file and returns the lowercased 64-character hex digest.
pub fn parse_sha256_file(contents: &str) -> Result<String, String> {
    let token = contents
        .split_whitespace()
        .next()
        .ok_or_else(|| "Empty .sha256 checksum file".to_string())?;
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid SHA-256 digest: {token}"));
    }
    Ok(token.to_ascii_lowercase())
}

/// Verifies `codesign -dvv` stderr output matches expected bundle ID, Team ID, Developer ID
/// Authority, and hardened runtime flag.
pub fn verify_codesign_dvv_output(
    output: &str,
    expected_bundle_id: &str,
    expected_team_id: &str,
) -> Result<(), String> {
    let expected_id_line = format!("Identifier={expected_bundle_id}");
    let expected_team_line = format!("TeamIdentifier={expected_team_id}");

    let mut has_id = false;
    let mut has_team = false;
    let mut has_authority = false;
    let mut has_runtime = false;

    for raw in output.lines() {
        let line = raw.trim();
        if line == expected_id_line {
            has_id = true;
        } else if line == expected_team_line {
            has_team = true;
        } else if line.starts_with("Authority=Developer ID Application:") {
            has_authority = true;
        } else if (line.starts_with("CodeDirectory ") || line.starts_with("flags="))
            && line.contains("flags=")
            && line.contains("(runtime)")
        {
            has_runtime = true;
        }
    }

    if !has_id {
        return Err(format!(
            "Code signature identifier mismatch (expected {expected_bundle_id})"
        ));
    }
    if !has_team {
        return Err(format!(
            "Code signature TeamIdentifier mismatch (expected {expected_team_id})"
        ));
    }
    if !has_authority {
        return Err("Missing Developer ID Application signing authority".to_string());
    }
    if !has_runtime {
        return Err("Hardened runtime flag is missing from code signature".to_string());
    }
    Ok(())
}

/// Resolves the enclosing `*.app` bundle path when running from `<App>.app/Contents/MacOS/<bin>`.
pub fn resolve_install_target(current_exe: &Path) -> Result<PathBuf, String> {
    let macos_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot determine executable directory".to_string())?;
    let contents_dir = macos_dir
        .parent()
        .ok_or_else(|| "Slat is not running from an app bundle".to_string())?;
    let app_dir = contents_dir
        .parent()
        .ok_or_else(|| "Slat is not running from an app bundle".to_string())?;

    let is_macos = macos_dir.file_name() == Some(OsStr::new("MacOS"));
    let is_contents = contents_dir.file_name() == Some(OsStr::new("Contents"));
    let is_app = app_dir
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));

    if !is_macos || !is_contents || !is_app {
        return Err(
            "In-app updates are only available when running the packaged Slat.app".to_string(),
        );
    }

    Ok(app_dir
        .canonicalize()
        .unwrap_or_else(|_| app_dir.to_path_buf()))
}

/// Backend abstraction allowing deterministic mock tests and `--smoke` runs.
pub trait UpdaterBackend: Send + Sync {
    fn supports_background_checks(&self) -> bool;
    fn should_quit_after_swap(&self) -> bool;
    fn check_latest(&self) -> Result<Option<UpdateRelease>, String>;
    fn download_and_stage(
        &self,
        release: &UpdateRelease,
        on_progress: &(dyn Fn(UpdateProgress) + Send + Sync),
    ) -> Result<StagedUpdate, String>;
    fn launch_swap_and_relaunch(&self, staged: &StagedUpdate) -> Result<(), String>;
}

struct MountGuard {
    mount_point: PathBuf,
    mounted: bool,
}

impl Drop for MountGuard {
    fn drop(&mut self) {
        if self.mounted {
            let _ = Command::new(HDIUTIL_BIN)
                .args(["detach", "-force"])
                .arg(&self.mount_point)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn check_parent_writable(target_app: &Path) -> Result<PathBuf, String> {
    let parent = target_app
        .parent()
        .ok_or_else(|| "Cannot determine installation directory".to_string())?;
    let probe = parent.join(format!(".slat-update-write-test-{}", std::process::id()));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            Ok(parent.to_path_buf())
        }
        Err(_) => Err("Move Slat.app to a writable Applications folder to auto-update".to_string()),
    }
}

fn updates_cache_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let dir = PathBuf::from(home).join("Library/Caches/slat/updates");
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    std::env::temp_dir()
}

fn verify_staged_app(staged_app: &Path, expected_version: &str) -> Result<(), String> {
    let deep = Command::new(CODESIGN_BIN)
        .args(["--verify", "--deep", "--strict"])
        .arg(staged_app)
        .output()
        .map_err(|e| format!("codesign --verify failed to spawn: {e}"))?;
    if !deep.status.success() {
        return Err(format!(
            "Code signature verification failed: {}",
            String::from_utf8_lossy(&deep.stderr).trim()
        ));
    }

    let app_dvv = Command::new(CODESIGN_BIN)
        .args(["-dvv"])
        .arg(staged_app)
        .output()
        .map_err(|e| format!("codesign -dvv failed to spawn: {e}"))?;
    let app_dvv_text = String::from_utf8_lossy(&app_dvv.stderr);
    verify_codesign_dvv_output(&app_dvv_text, EXPECTED_BUNDLE_ID, EXPECTED_TEAM_ID)?;

    let engine_app = staged_app.join("Contents/Resources/Slat Engine.app");
    let engine_dvv = Command::new(CODESIGN_BIN)
        .args(["-dvv"])
        .arg(&engine_app)
        .output()
        .map_err(|e| format!("codesign -dvv (engine) failed to spawn: {e}"))?;
    let engine_dvv_text = String::from_utf8_lossy(&engine_dvv.stderr);
    verify_codesign_dvv_output(
        &engine_dvv_text,
        EXPECTED_ENGINE_BUNDLE_ID,
        EXPECTED_TEAM_ID,
    )?;

    let spctl = Command::new(SPCTL_BIN)
        .args(["--assess", "--type", "execute"])
        .arg(staged_app)
        .output()
        .map_err(|e| format!("spctl failed to spawn: {e}"))?;
    if !spctl.status.success() {
        return Err(format!(
            "Gatekeeper rejected staged app: {}",
            String::from_utf8_lossy(&spctl.stderr).trim()
        ));
    }

    let plist_path = staged_app.join("Contents/Info.plist");
    let plist = Command::new(PLIST_BUDDY_BIN)
        .args(["-c", "Print :CFBundleShortVersionString"])
        .arg(&plist_path)
        .output()
        .map_err(|e| format!("PlistBuddy failed to spawn: {e}"))?;
    if !plist.status.success() {
        return Err("Failed to read CFBundleShortVersionString from staged app".to_string());
    }
    let actual_ver = String::from_utf8_lossy(&plist.stdout).trim().to_string();
    let expected_norm = expected_version
        .trim()
        .strip_prefix('v')
        .or_else(|| expected_version.trim().strip_prefix('V'))
        .unwrap_or(expected_version.trim());
    if actual_ver != expected_norm {
        return Err(format!(
            "Staged app version mismatch (expected {expected_norm}, got {actual_ver})"
        ));
    }

    Ok(())
}

/// Production macOS updater using GitHub Releases and macOS system verification tools.
pub struct LiveUpdaterBackend {
    api_url: String,
}

impl Default for LiveUpdaterBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveUpdaterBackend {
    pub fn new() -> Self {
        let api_url = std::env::var("SLAT_UPDATE_API_URL")
            .ok()
            .filter(|u| is_allowed_api_url(u))
            .unwrap_or_else(|| DEFAULT_RELEASES_API_URL.to_string());
        Self { api_url }
    }
}

impl UpdaterBackend for LiveUpdaterBackend {
    fn supports_background_checks(&self) -> bool {
        true
    }

    fn should_quit_after_swap(&self) -> bool {
        true
    }

    fn check_latest(&self) -> Result<Option<UpdateRelease>, String> {
        if !is_allowed_api_url(&self.api_url) {
            return Err("Invalid update feed URL".to_string());
        }
        let mut cmd = Command::new(CURL_BIN);
        if self.api_url.starts_with("https://") {
            cmd.args(["--proto", "=https", "--proto-redir", "=https"]);
        }
        let ua = format!("Slat/{CURRENT_VERSION}");
        let output = cmd
            .args([
                "-fsSL",
                "--connect-timeout",
                "15",
                "--max-time",
                "30",
                "-H",
                "Accept: application/vnd.github+json",
                "-H",
                &format!("User-Agent: {ua}"),
                &self.api_url,
            ])
            .output()
            .map_err(|e| format!("Failed to invoke curl: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("Update check failed (curl exit {:?})", output.status.code())
            } else {
                format!("Update check failed: {err}")
            });
        }
        let releases: Vec<GitHubRelease> = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("Invalid GitHub Releases JSON: {e}"))?;
        Ok(select_newer_release(
            CURRENT_VERSION,
            current_arch_suffix(),
            &releases,
        ))
    }

    fn download_and_stage(
        &self,
        release: &UpdateRelease,
        on_progress: &(dyn Fn(UpdateProgress) + Send + Sync),
    ) -> Result<StagedUpdate, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Cannot resolve current executable: {e}"))?;
        let target_app = resolve_install_target(&exe)?;
        let target_parent = check_parent_writable(&target_app)?;

        if !is_allowed_download_url(&release.dmg_url)
            || !is_allowed_download_url(&release.sha256_url)
        {
            return Err("Refusing non-HTTPS update URL".to_string());
        }

        let work_dir = TempDir::new_in(updates_cache_dir())
            .or_else(|_| TempDir::new())
            .map_err(|e| format!("Failed to create update temp directory: {e}"))?;

        let sha_out = Command::new(CURL_BIN)
            .args([
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-fsSL",
                "--connect-timeout",
                "15",
                "--max-time",
                "30",
                &release.sha256_url,
            ])
            .output()
            .map_err(|e| format!("Failed to download checksum: {e}"))?;
        if !sha_out.status.success() {
            return Err("Failed to download release checksum".to_string());
        }
        let expected_sha = parse_sha256_file(&String::from_utf8_lossy(&sha_out.stdout))?;

        let dmg_path = work_dir.path().join(&release.dmg_name);
        let mut child = Command::new(CURL_BIN)
            .args([
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-fsSL",
                "--connect-timeout",
                "15",
                "--max-time",
                "600",
                "-o",
            ])
            .arg(&dmg_path)
            .arg(&release.dmg_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to start download: {e}"))?;

        on_progress(UpdateProgress::Downloading(
            (release.dmg_size_bytes > 0).then_some(0),
        ));
        let mut last_pct: Option<u8> = None;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        let mut err = String::new();
                        if let Some(mut stderr) = child.stderr.take() {
                            use std::io::Read;
                            let _ = stderr.read_to_string(&mut err);
                        }
                        let trimmed = err.trim();
                        return Err(if trimmed.is_empty() {
                            "Download failed".to_string()
                        } else {
                            format!("Download failed: {trimmed}")
                        });
                    }
                    break;
                }
                Ok(None) => {
                    if release.dmg_size_bytes > 0
                        && let Ok(meta) = fs::metadata(&dmg_path)
                    {
                        let pct = ((meta.len().saturating_mul(100)) / release.dmg_size_bytes)
                            .min(99) as u8;
                        if last_pct != Some(pct) {
                            last_pct = Some(pct);
                            on_progress(UpdateProgress::Downloading(Some(pct)));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => return Err(format!("Failed monitoring download: {e}")),
            }
        }

        on_progress(UpdateProgress::Verifying);

        let sum_out = Command::new(SHASUM_BIN)
            .args(["-a", "256"])
            .arg(&dmg_path)
            .output()
            .map_err(|e| format!("Failed to compute SHA-256: {e}"))?;
        if !sum_out.status.success() {
            return Err("Failed to compute DMG SHA-256".to_string());
        }
        let actual_sha = parse_sha256_file(&String::from_utf8_lossy(&sum_out.stdout))?;
        if actual_sha != expected_sha {
            return Err(format!(
                "SHA-256 mismatch (expected {expected_sha}, got {actual_sha})"
            ));
        }

        let mount_point = work_dir.path().join("mnt");
        fs::create_dir_all(&mount_point)
            .map_err(|e| format!("Failed to create DMG mount point: {e}"))?;
        let attach = Command::new(HDIUTIL_BIN)
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount_point)
            .arg(&dmg_path)
            .output()
            .map_err(|e| format!("Failed to run hdiutil attach: {e}"))?;
        if !attach.status.success() {
            return Err(format!(
                "Failed to mount DMG: {}",
                String::from_utf8_lossy(&attach.stderr).trim()
            ));
        }
        let _mount_guard = MountGuard {
            mount_point: mount_point.clone(),
            mounted: true,
        };

        let mounted_app = mount_point.join("Slat.app");
        if !mounted_app.is_dir() {
            return Err("Downloaded DMG does not contain Slat.app".to_string());
        }

        let pid = std::process::id();
        let staged_app = target_parent.join(format!(".Slat.app.update-{pid}"));
        let backup_app = target_parent.join(format!(".Slat.app.backup-{pid}"));
        let _ = fs::remove_dir_all(&staged_app);

        let copy = Command::new(DITTO_BIN)
            .arg(&mounted_app)
            .arg(&staged_app)
            .output()
            .map_err(|e| format!("Failed to run ditto: {e}"))?;
        if !copy.status.success() {
            let _ = fs::remove_dir_all(&staged_app);
            return Err(format!(
                "Failed to stage updated app: {}",
                String::from_utf8_lossy(&copy.stderr).trim()
            ));
        }

        if let Err(err) = verify_staged_app(&staged_app, &release.version) {
            let _ = fs::remove_dir_all(&staged_app);
            return Err(err);
        }

        Ok(StagedUpdate {
            target_app,
            staged_app,
            backup_app,
        })
    }

    fn launch_swap_and_relaunch(&self, staged: &StagedUpdate) -> Result<(), String> {
        let script = r#"
pid="$1"
target="$2"
staged="$3"
backup="$4"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do
  sleep 0.1
  i=$((i + 1))
done
rm -rf "$backup"
if mv "$target" "$backup"; then
  if mv "$staged" "$target"; then
    rm -rf "$backup"
    /usr/bin/open -n "$target"
  else
    mv "$backup" "$target"
    /usr/bin/open -n "$target"
    exit 1
  fi
else
  exit 1
fi
"#;
        Command::new(SHELL_BIN)
            .arg("-c")
            .arg(script)
            .arg("--")
            .arg(std::process::id().to_string())
            .arg(&staged.target_app)
            .arg(&staged.staged_app)
            .arg(&staged.backup_app)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to launch update swap helper: {e}"))?;
        Ok(())
    }
}

/// Deterministic mock updater backend for unit tests and `--smoke`.
pub struct MockUpdaterBackend {
    next_release: Mutex<Result<Option<UpdateRelease>, String>>,
    stage_result: Mutex<Result<(), String>>,
    check_count: AtomicUsize,
    swap_launched: AtomicBool,
}

impl MockUpdaterBackend {
    pub fn idle() -> Self {
        Self {
            next_release: Mutex::new(Ok(None)),
            stage_result: Mutex::new(Ok(())),
            check_count: AtomicUsize::new(0),
            swap_launched: AtomicBool::new(false),
        }
    }

    pub fn with_release(release: UpdateRelease) -> Self {
        Self {
            next_release: Mutex::new(Ok(Some(release))),
            stage_result: Mutex::new(Ok(())),
            check_count: AtomicUsize::new(0),
            swap_launched: AtomicBool::new(false),
        }
    }

    pub fn set_next_release(&self, result: Result<Option<UpdateRelease>, String>) {
        *self.next_release.lock().unwrap_or_else(|e| e.into_inner()) = result;
    }

    pub fn set_stage_result(&self, result: Result<(), String>) {
        *self.stage_result.lock().unwrap_or_else(|e| e.into_inner()) = result;
    }

    pub fn check_count(&self) -> usize {
        self.check_count.load(AtomicOrdering::SeqCst)
    }

    pub fn swap_launched(&self) -> bool {
        self.swap_launched.load(AtomicOrdering::SeqCst)
    }
}

impl UpdaterBackend for MockUpdaterBackend {
    fn supports_background_checks(&self) -> bool {
        false
    }

    fn should_quit_after_swap(&self) -> bool {
        false
    }

    fn check_latest(&self) -> Result<Option<UpdateRelease>, String> {
        self.check_count.fetch_add(1, AtomicOrdering::SeqCst);
        self.next_release
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn download_and_stage(
        &self,
        release: &UpdateRelease,
        on_progress: &(dyn Fn(UpdateProgress) + Send + Sync),
    ) -> Result<StagedUpdate, String> {
        on_progress(UpdateProgress::Downloading(Some(50)));
        on_progress(UpdateProgress::Verifying);
        self.stage_result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        let base = std::env::temp_dir().join(format!("slat-mock-update-{}", release.version));
        Ok(StagedUpdate {
            target_app: base.join("Slat.app"),
            staged_app: base.join(".Slat.app.update"),
            backup_app: base.join(".Slat.app.backup"),
        })
    }

    fn launch_swap_and_relaunch(&self, _staged: &StagedUpdate) -> Result<(), String> {
        self.swap_launched.store(true, AtomicOrdering::SeqCst);
        Ok(())
    }
}

pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    fn make_release(
        tag: &str,
        draft: bool,
        prerelease: bool,
        dmg_name: &str,
        dmg_url: &str,
        sha_url: Option<&str>,
    ) -> GitHubRelease {
        let mut assets = vec![GitHubAsset {
            name: dmg_name.to_string(),
            browser_download_url: dmg_url.to_string(),
            size: 100_000,
        }];
        if let Some(u) = sha_url {
            assets.push(GitHubAsset {
                name: format!("{dmg_name}.sha256"),
                browser_download_url: u.to_string(),
                size: 80,
            });
        }
        GitHubRelease {
            tag_name: tag.to_string(),
            draft,
            prerelease,
            html_url: format!("https://github.com/xchrisbailey/slat/releases/tag/{tag}"),
            body: Some("notes".to_string()),
            assets,
        }
    }

    #[test]
    fn semver_parse_and_ordering() {
        assert_eq!(SemVer::parse("bad"), None);
        assert_eq!(SemVer::parse("1.2"), None);
        assert_eq!(SemVer::parse("1.2.3-"), None);
        assert_eq!(SemVer::parse("1.2.3-alpha..1"), None);

        let v010 = SemVer::parse("0.1.0").unwrap();
        let v010_v = SemVer::parse("v0.1.0").unwrap();
        assert_eq!(v010, v010_v);

        let v020_a1 = SemVer::parse("v0.2.0-alpha.1").unwrap();
        let v020_a2 = SemVer::parse("v0.2.0-alpha.2").unwrap();
        let v020_a10 = SemVer::parse("v0.2.0-alpha.10").unwrap();
        let v020_b1 = SemVer::parse("v0.2.0-beta.1").unwrap();
        let v020 = SemVer::parse("0.2.0").unwrap();
        assert!(v010 < v020_a1);
        assert!(v020_a1 < v020_a2);
        assert!(v020_a2 < v020_a10);
        assert!(v020_a10 < v020_b1);
        assert!(v020_b1 < v020);
    }

    #[test]
    fn semver_ord_laws_pbt() {
        let ver_gen = pbt_gen::tuple((
            pbt_gen::u64_range(0..=9),
            pbt_gen::u64_range(0..=9),
            pbt_gen::u64_range(0..=9),
            pbt_gen::bool(),
            pbt_gen::u64_range(0..=4),
        ))
        .map(|(maj, min, pat, is_pre, n)| SemVer {
            major: maj,
            minor: min,
            patch: pat,
            pre: is_pre.then(|| format!("rc.{n}")),
        });
        let triple = pbt_gen::tuple((ver_gen.clone(), ver_gen.clone(), ver_gen));
        property(triple, |_cx, (a, b, c)| {
            // Antisymmetry & transitivity.
            prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
            if a <= b && b <= c {
                prop_assert!(a <= c);
            }
            if a < b && b < c {
                prop_assert!(a < c);
            }
        })
        .check();
    }

    #[test]
    fn select_newer_release_filters_and_picks_highest() {
        let releases = vec![
            // Older / equal
            make_release(
                "v0.1.0",
                false,
                true,
                "Slat-0.1.0-arm64.dmg",
                "https://example.com/0.1.0.dmg",
                Some("https://example.com/0.1.0.dmg.sha256"),
            ),
            // Draft (must ignore)
            make_release(
                "v9.0.0",
                true,
                false,
                "Slat-9.0.0-arm64.dmg",
                "https://example.com/9.0.0.dmg",
                Some("https://example.com/9.0.0.dmg.sha256"),
            ),
            // Wrong arch (must ignore)
            make_release(
                "v2.0.0",
                false,
                true,
                "Slat-2.0.0-x86_64.dmg",
                "https://example.com/2.0.0.dmg",
                Some("https://example.com/2.0.0.dmg.sha256"),
            ),
            // Missing .sha256 (must ignore)
            make_release(
                "v1.5.0",
                false,
                false,
                "Slat-1.5.0-arm64.dmg",
                "https://example.com/1.5.0.dmg",
                None,
            ),
            // Non-HTTPS URL (must ignore)
            make_release(
                "v1.4.0",
                false,
                false,
                "Slat-1.4.0-arm64.dmg",
                "http://example.com/1.4.0.dmg",
                Some("https://example.com/1.4.0.dmg.sha256"),
            ),
            // Valid prerelease (should be selected over 0.2.0)
            make_release(
                "v0.3.0",
                false,
                true,
                "Slat-0.3.0-arm64.dmg",
                "https://example.com/0.3.0.dmg",
                Some("https://example.com/0.3.0.dmg.sha256"),
            ),
            make_release(
                "v0.2.0",
                false,
                true,
                "Slat-0.2.0-arm64.dmg",
                "https://example.com/0.2.0.dmg",
                Some("https://example.com/0.2.0.dmg.sha256"),
            ),
        ];

        let picked = select_newer_release("0.1.0", "-arm64.dmg", &releases).unwrap();
        assert_eq!(picked.version, "0.3.0");
        assert_eq!(picked.dmg_name, "Slat-0.3.0-arm64.dmg");
    }

    #[test]
    fn parse_sha256_file_accepts_valid_and_rejects_bad() {
        let valid = "ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789  Slat-0.2.0-arm64.dmg\n";
        assert_eq!(
            parse_sha256_file(valid).unwrap(),
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
        );
        assert!(parse_sha256_file("").is_err());
        assert!(parse_sha256_file("deadbeef  file.dmg").is_err());
        assert!(
            parse_sha256_file("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz")
                .is_err()
        );
    }

    #[test]
    fn verify_codesign_dvv_output_checks_all_fields() {
        let good = r#"Executable=/Applications/Slat.app/Contents/MacOS/slat-app
Identifier=dev.slat.browser
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20500 size=534876 flags=0x10000(runtime) hashes=16708+3 location=embedded
Authority=Developer ID Application: EXAMPLE (5U2B7W5F39)
Authority=Developer ID Certification Authority
TeamIdentifier=5U2B7W5F39
"#;
        assert!(verify_codesign_dvv_output(good, EXPECTED_BUNDLE_ID, EXPECTED_TEAM_ID).is_ok());
        assert!(
            verify_codesign_dvv_output(good, EXPECTED_ENGINE_BUNDLE_ID, EXPECTED_TEAM_ID).is_err()
        );
        assert!(verify_codesign_dvv_output(good, EXPECTED_BUNDLE_ID, "OTHERTEAM1").is_err());

        let no_runtime = good.replace("(runtime)", "(none)");
        assert!(
            verify_codesign_dvv_output(&no_runtime, EXPECTED_BUNDLE_ID, EXPECTED_TEAM_ID).is_err()
        );

        let wrong_auth = good.replace("Developer ID Application:", "Apple Development:");
        assert!(
            verify_codesign_dvv_output(&wrong_auth, EXPECTED_BUNDLE_ID, EXPECTED_TEAM_ID).is_err()
        );
    }

    #[test]
    fn resolve_install_target_accepts_bundle_and_rejects_bare_binary() {
        let tmp = TempDir::new().unwrap();
        let exe = tmp.path().join("Slat.app/Contents/MacOS/slat-app");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"").unwrap();
        let target = resolve_install_target(&exe).unwrap();
        assert_eq!(target, tmp.path().join("Slat.app").canonicalize().unwrap());

        let bare = tmp.path().join("target/debug/slat-app");
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        fs::write(&bare, b"").unwrap();
        assert!(resolve_install_target(&bare).is_err());
    }
}
