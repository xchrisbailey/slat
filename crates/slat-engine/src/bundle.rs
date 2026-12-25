//! macOS `.app` bundle path resolution for `slat-engine`.
//!
//! When `Slat Engine.app` is nested inside `Slat.app/Contents/Resources/`, CEF defaults empty
//! `framework_dir_path` and `main_bundle_path` fields to the top-level `.app` bundle (`Slat.app`),
//! which crashes in `cef_initialize` (exit 133) and in GPU/Network subprocesses. Resolving both
//! paths relative to the `slat-engine` executable keeps CEF anchored inside `Slat Engine.app`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Resolved bundle paths passed to `cef::Settings` on macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineBundlePaths {
    pub browser_subprocess_path: PathBuf,
    pub framework_dir_path: Option<PathBuf>,
    pub main_bundle_path: Option<PathBuf>,
}

/// Resolves canonical absolute CEF subprocess, framework, and main-bundle paths from `exe`.
pub fn resolve_engine_bundle_paths(exe: &Path) -> EngineBundlePaths {
    let exe_dir = exe.parent();

    let browser_subprocess_path = exe_dir
        .map(|d| d.join("../Frameworks/slat-engine Helper.app/Contents/MacOS/slat-engine Helper"))
        .and_then(|p| p.canonicalize().ok())
        .unwrap_or_else(|| exe.to_path_buf());

    let framework_dir_path = exe_dir
        .map(|d| d.join("../Frameworks/Chromium Embedded Framework.framework"))
        .and_then(|p| p.canonicalize().ok())
        .filter(|p| p.is_dir());

    let main_bundle_path = exe_dir.and_then(|d| {
        let is_macos_dir = d.file_name() == Some(OsStr::new("MacOS"));
        let is_contents_parent = d
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == OsStr::new("Contents"));
        if is_macos_dir && is_contents_parent {
            d.join("../..").canonicalize().ok().filter(|p| p.is_dir())
        } else {
            None
        }
    });

    EngineBundlePaths {
        browser_subprocess_path,
        framework_dir_path,
        main_bundle_path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn populate_engine_bundle(engine_app: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let exe = engine_app.join("Contents/MacOS/slat-engine");
        let helper = engine_app
            .join("Contents/Frameworks/slat-engine Helper.app/Contents/MacOS/slat-engine Helper");
        let framework =
            engine_app.join("Contents/Frameworks/Chromium Embedded Framework.framework");
        fs::create_dir_all(exe.parent().unwrap()).expect("create MacOS dir");
        fs::create_dir_all(helper.parent().unwrap()).expect("create helper dir");
        fs::create_dir_all(&framework).expect("create framework dir");
        fs::write(&exe, b"").expect("write stub engine");
        fs::write(&helper, b"").expect("write stub helper");
        (exe, helper, framework)
    }

    #[test]
    fn nested_engine_bundle_resolves_to_engine_app_not_outer_app() {
        let tmp = TempDir::new("slat-bundle-nested");
        let outer_app = tmp.0.join("Slat.app");
        let outer_macos = outer_app.join("Contents/MacOS");
        fs::create_dir_all(&outer_macos).expect("create outer MacOS dir");
        let engine_app = outer_app.join("Contents/Resources/Slat Engine.app");
        let (exe, helper, framework) = populate_engine_bundle(&engine_app);

        let expected_engine = engine_app.canonicalize().unwrap();
        let expected_helper = helper.canonicalize().unwrap();
        let expected_framework = framework.canonicalize().unwrap();
        let outer_canonical = outer_app.canonicalize().unwrap();

        let resolved = resolve_engine_bundle_paths(&exe);
        assert_eq!(
            resolved.main_bundle_path.as_deref(),
            Some(expected_engine.as_path())
        );
        assert_ne!(
            resolved.main_bundle_path.as_deref(),
            Some(outer_canonical.as_path())
        );
        assert_eq!(
            resolved.framework_dir_path.as_deref(),
            Some(expected_framework.as_path())
        );
        assert_eq!(resolved.browser_subprocess_path, expected_helper);

        // Non-canonical path traversing outer MacOS/../Resources/... must resolve identically.
        let non_canonical =
            outer_macos.join("../Resources/Slat Engine.app/Contents/MacOS/slat-engine");
        let resolved_non_canonical = resolve_engine_bundle_paths(&non_canonical);
        assert_eq!(resolved_non_canonical, resolved);
    }

    #[test]
    fn standalone_engine_bundle_resolves_identically() {
        let tmp = TempDir::new("slat-bundle-standalone");
        let engine_app = tmp.0.join("Slat Engine.app");
        let (exe, helper, framework) = populate_engine_bundle(&engine_app);

        let resolved = resolve_engine_bundle_paths(&exe);
        assert_eq!(
            resolved.main_bundle_path.as_deref(),
            Some(engine_app.canonicalize().unwrap().as_path())
        );
        assert_eq!(
            resolved.framework_dir_path.as_deref(),
            Some(framework.canonicalize().unwrap().as_path())
        );
        assert_eq!(
            resolved.browser_subprocess_path,
            helper.canonicalize().unwrap()
        );
    }
}
