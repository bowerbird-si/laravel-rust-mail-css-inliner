//! Bounded nonblocking stylesheet loading and capability-based `<link>` directory containment.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions as CapOpenOptions};

use crate::error::{Error, sanitize_href};

/// Custom loader for `<link rel="stylesheet" href="...">` tags discovered in HTML documents.
///
/// By default the core crate never fetches remote URLs and only resolves local stylesheet links
/// inside explicitly configured [`CssInlinerBuilder::allowed_link_dirs`](crate::CssInlinerBuilder::allowed_link_dirs).
/// Callers that need custom resolution (such as in-memory asset maps or an allowlisted HTTP
/// fetcher) may implement this trait and attach it via
/// [`CssInlinerBuilder::stylesheet_loader`](crate::CssInlinerBuilder::stylesheet_loader).
pub trait StylesheetLoader: Send + Sync {
    /// Loads CSS text for `href`, enforcing a maximum response size of `max_bytes`.
    ///
    /// # Errors
    ///
    /// Return an [`Error`] if `href` is rejected or cannot be loaded.
    fn load(&self, href: &str, max_bytes: usize) -> Result<String, Error>;
}

/// Validates a configured path (CSS file or allowed directory) for basic structural invariants.
pub(crate) fn validate_config_path(path: &Path, kind: &str) -> Result<(), Error> {
    let raw = path.as_os_str();
    if raw.is_empty() {
        return Err(Error::InvalidConfigPath {
            message: format!("{kind} path must not be empty"),
        });
    }
    if raw.to_string_lossy().contains('\0') {
        return Err(Error::InvalidConfigPath {
            message: format!("{kind} path must not contain NUL bytes"),
        });
    }
    Ok(())
}

/// Opens an explicitly configured allowed link directory as a held capability-based [`Dir`].
///
/// Subsequent `<link rel="stylesheet" href="...">` opens execute relative to this held directory
/// descriptor (`openat2(RESOLVE_BENEATH)` on Linux, component-by-component containment on other
/// platforms), preventing directory-escape races between validation and opening.
pub(crate) fn open_allowed_dir(dir: &Path) -> Result<Dir, Error> {
    validate_config_path(dir, "allowed link directory")?;
    let label = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "<configured-dir>".to_owned());

    let handle = Dir::open_ambient_dir(dir, ambient_authority()).map_err(|source| Error::Io {
        path: label.clone(),
        source,
    })?;
    let meta = handle.dir_metadata().map_err(|source| Error::Io {
        path: label.clone(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(Error::InvalidConfigPath {
            message: format!("allowed link path `{label}` is not a directory"),
        });
    }
    Ok(handle)
}

/// Reads an explicitly configured CSS file with a nonblocking open, regular-file check on the
/// opened descriptor, and strict cumulative byte bound.
pub(crate) fn read_configured_css_file(
    path: &Path,
    already_used: usize,
    max_total_bytes: usize,
) -> Result<String, Error> {
    validate_config_path(path, "CSS file")?;
    let label = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "<configured-css>".to_owned());

    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NONBLOCK);
    }

    let file = opts.open(path).map_err(|source| Error::Io {
        path: label.clone(),
        source,
    })?;
    let meta = file.metadata().map_err(|source| Error::Io {
        path: label.clone(),
        source,
    })?;
    if !meta.is_file() {
        return Err(Error::InvalidConfigPath {
            message: format!("CSS file `{label}` is not a regular file"),
        });
    }
    read_bounded_utf8(file, &label, already_used, max_total_bytes)
}

/// Resolves a `<link rel="stylesheet" href="...">` attribute strictly inside held capability
/// directories `allowed_dirs`.
///
/// Security invariants:
/// - Rejects remote or scheme-qualified URLs (`http://`, `https://`, `//`, `file:`, `data:`, etc.)
///   with [`Error::RemoteStylesheetDisabled`].
/// - Rejects empty paths, NUL bytes, control characters, backslashes, absolute and drive-qualified
///   paths, `..` segments, and Windows device names before touching the filesystem.
/// - Opens the relative path through each held [`cap_std::fs::Dir`] with `O_NONBLOCK` on Unix so
///   containment is enforced during the open itself and special files such as FIFOs never block.
/// - Checks `metadata().is_file()` on the opened file handle and reads at most the remaining CSS
///   byte budget.
pub(crate) fn resolve_allowed_link(
    href: &str,
    allowed_dirs: &[Dir],
    already_used: usize,
    max_total_bytes: usize,
) -> Result<String, Error> {
    // Reject control characters before trimming so leading/trailing control bytes are not hidden.
    if href.chars().any(char::is_control) {
        return Err(Error::DisallowedStylesheetPath {
            href: sanitize_href(href),
        });
    }
    let trimmed = href.trim();
    if trimmed.is_empty() {
        return Err(Error::DisallowedStylesheetPath {
            href: sanitize_href(href),
        });
    }

    if is_remote_or_scheme_href(trimmed) {
        return Err(Error::RemoteStylesheetDisabled {
            href: sanitize_href(trimmed),
        });
    }

    if allowed_dirs.is_empty() {
        return Err(Error::DisallowedStylesheetPath {
            href: sanitize_href(trimmed),
        });
    }

    let rel_path = parse_safe_relative_path(trimmed).ok_or_else(|| Error::DisallowedStylesheetPath {
        href: sanitize_href(trimmed),
    })?;

    let mut opts = CapOpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NONBLOCK);
    }

    for dir in allowed_dirs {
        let Ok(file) = dir.open_with(&rel_path, &opts) else {
            continue;
        };
        let Ok(meta) = file.metadata() else {
            continue;
        };
        if !meta.is_file() {
            return Err(Error::DisallowedStylesheetPath {
                href: sanitize_href(trimmed),
            });
        }
        return read_bounded_utf8(
            file.into_std(),
            &sanitize_href(trimmed),
            already_used,
            max_total_bytes,
        );
    }

    Err(Error::DisallowedStylesheetPath {
        href: sanitize_href(trimmed),
    })
}

/// Returns `true` if `href` is protocol-relative (`//...`) or starts with an RFC 3986 URI scheme
/// (`http:`, `https:`, `file:`, `data:`, `ftp:`, etc.). A single ASCII letter followed by
/// a colon is treated as a Windows drive prefix on every platform.
pub(crate) fn is_remote_or_scheme_href(href: &str) -> bool {
    if href.starts_with("//") {
        return true;
    }
    let bytes = href.as_bytes();
    let Some(colon) = bytes.iter().position(|&b| b == b':') else {
        return false;
    };
    if colon < 2 {
        return false;
    }
    let scheme = &bytes[..colon];
    scheme[0].is_ascii_alphabetic()
        && scheme[1..]
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// Parses a strictly relative path without `..`, root, prefix, NUL, control characters,
/// backslashes, Windows alternate data stream colons, or reserved device names.
fn parse_safe_relative_path(href: &str) -> Option<PathBuf> {
    if href.contains('\0')
        || href.contains('\\')
        || href.contains(':')
        || href.chars().any(char::is_control)
        || href.starts_with('/')
    {
        return None;
    }

    let mut clean = PathBuf::new();
    for comp in Path::new(href).components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => {
                if is_windows_device_name(part.to_str()?) {
                    return None;
                }
                clean.push(part);
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    if clean.as_os_str().is_empty() {
        return None;
    }
    Some(clean)
}

fn is_windows_device_name(component: &str) -> bool {
    // Device names are reserved even with extensions or spaces before the extension.
    let stem = component.split('.').next().unwrap_or(component);
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
}

/// Reads UTF-8 text from an opened regular file without exceeding `max_total_bytes`.
fn read_bounded_utf8(
    file: File,
    label: &str,
    already_used: usize,
    max_total_bytes: usize,
) -> Result<String, Error> {
    let remaining = max_total_bytes.saturating_sub(already_used);
    if let Ok(meta) = file.metadata() {
        let file_len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
        if file_len > remaining {
            return Err(Error::CssTooLarge {
                actual: already_used.saturating_add(file_len),
                limit: max_total_bytes,
            });
        }
    }

    let cap = u64::try_from(remaining.saturating_add(1)).unwrap_or(u64::MAX);
    let mut buf = Vec::new();
    file.take(cap).read_to_end(&mut buf).map_err(|source| Error::Io {
        path: label.to_owned(),
        source,
    })?;

    if buf.len() > remaining {
        return Err(Error::CssTooLarge {
            actual: already_used.saturating_add(buf.len()),
            limit: max_total_bytes,
        });
    }

    String::from_utf8(buf).map_err(|_| Error::InvalidUtf8 {
        path: label.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_remote_and_scheme_hrefs() {
        assert!(is_remote_or_scheme_href("https://example.test/a.css"));
        assert!(is_remote_or_scheme_href("http://example.test/a.css"));
        assert!(is_remote_or_scheme_href("//example.test/a.css"));
        assert!(is_remote_or_scheme_href("file:///etc/passwd"));
        assert!(is_remote_or_scheme_href("data:text/css,body{}"));
        assert!(is_remote_or_scheme_href("HTTP://EXAMPLE.TEST/a.css"));
        assert!(is_remote_or_scheme_href("javascript:void(0)"));

        assert!(!is_remote_or_scheme_href("css/base.css"));
        assert!(!is_remote_or_scheme_href("./css/base.css"));
        assert!(!is_remote_or_scheme_href("/etc/passwd"));
        assert!(!is_remote_or_scheme_href(r"C:\styles\base.css"));
        assert!(!is_remote_or_scheme_href("c:/styles/base.css"));
        assert!(!is_remote_or_scheme_href("Z:relative.css"));
    }

    #[test]
    fn rejects_unsafe_relative_paths() {
        assert!(parse_safe_relative_path("../secret.css").is_none());
        assert!(parse_safe_relative_path("css/../../secret.css").is_none());
        assert!(parse_safe_relative_path("/etc/passwd").is_none());
        assert!(parse_safe_relative_path("css\\base.css").is_none());
        assert!(parse_safe_relative_path("css/base.css\0.txt").is_none());
        assert!(parse_safe_relative_path("C:secret.css").is_none());
        assert!(parse_safe_relative_path("a.css:stream").is_none());
        assert!(parse_safe_relative_path(".").is_none());

        assert_eq!(
            parse_safe_relative_path("./css/base.css"),
            Some(PathBuf::from("css/base.css"))
        );
        assert_eq!(
            parse_safe_relative_path("css/base.css"),
            Some(PathBuf::from("css/base.css"))
        );
    }

    #[test]
    fn rejects_windows_device_names_in_any_path_component() {
        for href in [
            "CON",
            "con.css",
            "PrN.",
            "./AUX/site.css",
            "css/NUL.min.css",
            "sub/Nul.../site.css",
            "sub/com1 .css",
            "sub/cOm².min.css",
            "LPT³/site.css",
            "css/lpt1 ",
        ] {
            assert!(parse_safe_relative_path(href).is_none(), "{href}");
        }

        for device in ["COM", "LPT"] {
            for digit in ['1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³'] {
                let href = format!("css/{device}{digit}.css");
                assert!(parse_safe_relative_path(&href).is_none(), "{href}");
            }
        }

        for href in [
            "css/control.css",
            "com0.css",
            "lpt10.css",
            "com⁴.css",
            "con_theme/site.css",
        ] {
            assert_eq!(parse_safe_relative_path(href), Some(PathBuf::from(href)));
        }
    }
}
