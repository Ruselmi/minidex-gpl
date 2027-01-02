// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic discovery and loading of the optional `minidex_m8_native`
//! shared library used by Windows and Linux release bundles.
//!
//! Resolution order:
//!
//! 1. `M8_NATIVE_LIB_DIR` (when set, used strictly: no fallback is attempted).
//! 2. The executable directory.
//! 3. `<exe dir>/lib` (portable bundle layout).
//! 4. `<exe dir>/../lib` and `<exe dir>/../lib64` (system-style bundle layout).
//! 5. `PATH` on Windows, `LD_LIBRARY_PATH` on Linux (`DYLD_LIBRARY_PATH` on macOS).
//!
//! Candidates are checked in that order and the first existing regular file
//! wins. Failures list every searched path, the expected file names and the
//! environment variable that can override the search.

use libloading::Library;
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// Base name of the native bridge shared library.
pub const NATIVE_LIB_BASE_NAME: &str = "minidex_m8_native";

/// Environment variable that pins the directory holding the native library.
pub const NATIVE_LIB_DIR_ENV: &str = "M8_NATIVE_LIB_DIR";

/// Host platform family used to derive file names and search-path variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    MacOs,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    /// Library file names in preference order for this platform.
    pub fn file_names(self) -> &'static [&'static str] {
        match self {
            Self::Windows => &["minidex_m8_native.dll"],
            Self::Linux => &["libminidex_m8_native.so", "libminidex_m8_native.so.1"],
            Self::MacOs => &["libminidex_m8_native.dylib"],
        }
    }

    /// Environment variable holding the shared-library search path.
    pub fn search_path_env(self) -> &'static str {
        match self {
            Self::Windows => "PATH",
            Self::Linux => "LD_LIBRARY_PATH",
            Self::MacOs => "DYLD_LIBRARY_PATH",
        }
    }
}

/// Where a candidate path came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeLibOrigin {
    EnvDir,
    ExeDir,
    ExeLibDir,
    BundleLibDir,
    SearchPathEnv,
}

impl NativeLibOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::EnvDir => "M8_NATIVE_LIB_DIR",
            Self::ExeDir => "executable directory",
            Self::ExeLibDir => "bundle lib directory",
            Self::BundleLibDir => "bundle lib directory (parent)",
            Self::SearchPathEnv => "library search path",
        }
    }
}

/// One candidate library path plus its origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeLibCandidate {
    pub path: PathBuf,
    pub origin: NativeLibOrigin,
}

/// Inputs for deterministic native-library resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeLibSearch {
    pub platform: Platform,
    pub env_dir: Option<PathBuf>,
    pub exe_dir: Option<PathBuf>,
    pub search_paths: Vec<PathBuf>,
}

impl NativeLibSearch {
    /// Snapshot the current process environment and executable location.
    pub fn capture_current() -> Self {
        Self::capture_for(Platform::current())
    }

    /// Same as [`Self::capture_current`] with an explicit platform; mainly
    /// useful for tests and diagnostics.
    pub fn capture_for(platform: Platform) -> Self {
        let env_dir = std::env::var_os(NATIVE_LIB_DIR_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        let search_paths = std::env::var_os(platform.search_path_env())
            .map(|value| {
                std::env::split_paths(&value)
                    .filter(|entry| !entry.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            platform,
            env_dir,
            exe_dir,
            search_paths,
        }
    }
}

/// A resolved existing library file and the reason it was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNativeLib {
    pub path: PathBuf,
    pub origin: NativeLibOrigin,
}

/// Errors returned by native library discovery and loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeLibError {
    EnvDirMissing {
        dir: PathBuf,
    },
    EnvDirNotDirectory {
        dir: PathBuf,
    },
    EnvLibMissing {
        dir: PathBuf,
        names: Vec<&'static str>,
    },
    NotFound {
        names: Vec<&'static str>,
        search_path_env: &'static str,
        searched: Vec<NativeLibCandidate>,
    },
    LoadFailed {
        path: PathBuf,
        reason: String,
    },
}

fn format_names(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl fmt::Display for NativeLibError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnvDirMissing { dir } => write!(
                f,
                "{NATIVE_LIB_DIR_ENV}={} does not exist; set it to the directory containing \
                 the {NATIVE_LIB_BASE_NAME} shared library, or unset it to allow bundle discovery",
                dir.display()
            ),
            Self::EnvDirNotDirectory { dir } => write!(
                f,
                "{NATIVE_LIB_DIR_ENV}={} is not a directory; point it at the directory \
                 containing the {NATIVE_LIB_BASE_NAME} shared library",
                dir.display()
            ),
            Self::EnvLibMissing { dir, names } => write!(
                f,
                "{NATIVE_LIB_BASE_NAME} shared library not found in \
                 {NATIVE_LIB_DIR_ENV}={}: expected one of {}. Unset {NATIVE_LIB_DIR_ENV} to \
                 allow executable-directory and search-path fallbacks",
                dir.display(),
                format_names(names)
            ),
            Self::NotFound {
                names,
                search_path_env,
                searched,
            } => {
                writeln!(
                    f,
                    "{NATIVE_LIB_BASE_NAME} shared library not found (expected one of {}).",
                    format_names(names)
                )?;
                if searched.is_empty() {
                    writeln!(f, "No candidate locations were configured.")?;
                } else {
                    writeln!(f, "Searched (in order):")?;
                    for candidate in searched {
                        let origin = match candidate.origin {
                            NativeLibOrigin::SearchPathEnv => search_path_env.to_string(),
                            other => other.label().to_string(),
                        };
                        writeln!(f, "  - {} [{origin}]", candidate.path.display())?;
                    }
                }
                write!(
                    f,
                    "Place the library next to the executable, in <exe dir>/lib (or \
                     <exe dir>/../lib), or in a directory listed by {search_path_env}; \
                     alternatively set {NATIVE_LIB_DIR_ENV} to its directory."
                )
            }
            Self::LoadFailed { path, reason } => write!(
                f,
                "failed to load {NATIVE_LIB_BASE_NAME} from {}: {reason}. Ensure the file \
                 matches this platform and architecture and that dependent libraries are \
                 next to it or on {}.",
                path.display(),
                Platform::current().search_path_env()
            ),
        }
    }
}

impl std::error::Error for NativeLibError {}

/// Build the deterministic candidate list for `search`.
///
/// When `env_dir` is set only that directory is considered so an explicit
/// override can never silently fall back to a different build.
pub fn candidate_locations(search: &NativeLibSearch) -> Vec<NativeLibCandidate> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |path: PathBuf, origin: NativeLibOrigin| {
        if seen.insert(path.clone()) {
            candidates.push(NativeLibCandidate { path, origin });
        }
    };

    if let Some(env_dir) = &search.env_dir {
        for name in search.platform.file_names() {
            push(env_dir.join(name), NativeLibOrigin::EnvDir);
        }
        return candidates;
    }

    if let Some(exe_dir) = &search.exe_dir {
        for name in search.platform.file_names() {
            push(exe_dir.join(name), NativeLibOrigin::ExeDir);
        }
        for name in search.platform.file_names() {
            push(exe_dir.join("lib").join(name), NativeLibOrigin::ExeLibDir);
        }
        if let Some(parent) = exe_dir.parent() {
            for subdir in ["lib", "lib64"] {
                for name in search.platform.file_names() {
                    push(
                        parent.join(subdir).join(name),
                        NativeLibOrigin::BundleLibDir,
                    );
                }
            }
        }
    }

    for dir in &search.search_paths {
        for name in search.platform.file_names() {
            push(dir.join(name), NativeLibOrigin::SearchPathEnv);
        }
    }

    candidates
}

/// Resolve an existing native library for the current process.
pub fn resolve_native_lib() -> Result<ResolvedNativeLib, NativeLibError> {
    resolve_native_lib_in(&NativeLibSearch::capture_current())
}

/// Resolve an existing native library for the supplied search configuration.
pub fn resolve_native_lib_in(
    search: &NativeLibSearch,
) -> Result<ResolvedNativeLib, NativeLibError> {
    if let Some(env_dir) = &search.env_dir {
        if !env_dir.exists() {
            return Err(NativeLibError::EnvDirMissing {
                dir: env_dir.clone(),
            });
        }
        if !env_dir.is_dir() {
            return Err(NativeLibError::EnvDirNotDirectory {
                dir: env_dir.clone(),
            });
        }
    }

    let candidates = candidate_locations(search);
    if let Some(found) = candidates.iter().find(|candidate| candidate.path.is_file()) {
        return Ok(ResolvedNativeLib {
            path: found.path.clone(),
            origin: found.origin,
        });
    }

    if let Some(env_dir) = &search.env_dir {
        return Err(NativeLibError::EnvLibMissing {
            dir: env_dir.clone(),
            names: search.platform.file_names().to_vec(),
        });
    }

    Err(NativeLibError::NotFound {
        names: search.platform.file_names().to_vec(),
        search_path_env: search.platform.search_path_env(),
        searched: candidates,
    })
}

/// Loaded native bridge shared library together with its resolved origin.
pub struct LoadedNativeLib {
    library: Library,
    path: PathBuf,
    origin: NativeLibOrigin,
}

impl LoadedNativeLib {
    /// Resolve and load the library using the current process environment.
    pub fn load() -> Result<Self, NativeLibError> {
        Self::load_in(&NativeLibSearch::capture_current())
    }

    /// Resolve and load using an explicit search configuration.
    pub fn load_in(search: &NativeLibSearch) -> Result<Self, NativeLibError> {
        let resolved = resolve_native_lib_in(search)?;
        Self::load_resolved(resolved)
    }

    /// Load a previously resolved library path.
    pub fn load_resolved(resolved: ResolvedNativeLib) -> Result<Self, NativeLibError> {
        let library =
            unsafe { Library::new(&resolved.path) }.map_err(|err| NativeLibError::LoadFailed {
                path: resolved.path.clone(),
                reason: err.to_string(),
            })?;
        Ok(Self {
            library,
            path: resolved.path,
            origin: resolved.origin,
        })
    }

    /// Strictly load the library from `dir`, ignoring bundle and PATH search.
    pub fn load_from_dir(dir: &Path) -> Result<Self, NativeLibError> {
        let search = NativeLibSearch {
            platform: Platform::current(),
            env_dir: Some(dir.to_path_buf()),
            exe_dir: None,
            search_paths: Vec::new(),
        };
        Self::load_in(&search)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn origin(&self) -> NativeLibOrigin {
        self.origin
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn into_library(self) -> Library {
        self.library
    }
}
