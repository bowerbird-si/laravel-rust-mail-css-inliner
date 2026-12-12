//! Bounded stylesheet reading and allowlisted `<link>` resolution.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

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

/// Canonicalizes an explicitly configured allowed directory and verifies it is a directory.
pub(crate) fn canonicalize_allowed_dir(dir: &Path) -> Result<PathBuf, Error> {
    validate_config_path(dir, "allowed link directory")?;
    let canonical = std::fs::canonicalize(dir).map_err(|source| Error::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let meta = std::fs::metadata(&canonical).map_err(|source| Error::Io {
        path: dir.display().to_string(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(Error::InvalidConfigPath {
            message: format!("allowed link path `{}` is not a directory", dir.display()),
        });
    }
    Ok(canonical)
}

/// Reads an explicitly configured CSS file with a strict byte bound and regular-file check.
pub(crate) fn read_configured_css_file(
    path: &Path,
    already_used: usize,
    max_total_bytes: usize,
) -> Result<String, Error> {
    validate_config_path(path, "CSS file")?;
    let display = path.display().to_string();
    let file = File::open(path).map_err(|source| Error::Io {
        path: display.clone(),
        source,
    })?;
    let meta = file.metadata().map_err(|source| Error::Io {
        path: display.clone(),
        source,
    })?;
    if !meta.is_file() {
        return Err(Error::InvalidConfigPath {
            message: format!("CSS file `{display}` is not a regular file"),
        });
    }
    read_bounded_utf8(file, &display, already_used, max_total_bytes)
}

/// Resolves a `<link rel="stylesheet" href="...">` attribute strictly inside `allowed_roots`.
///
/// Security invariants:
/// - Rejects remote or scheme-qualified URLs (`http://`, `https://`, `//`, `file:`, `data:`, etc.)
///   with [`Error::RemoteStylesheetDisabled`].
/// - Rejects empty paths, NUL bytes, control characters, backslashes, absolute paths, and `..`
///   segments before touching the filesystem.
/// - Canonicalizes each candidate and verifies `canonical.starts_with(root)` so symlinks inside an
///   allowed directory can never escape the allowed root.
/// - Checks `metadata().is_file()` on the opened file handle and reads at most the remaining CSS
///   byte budget.
pub(crate) fn resolve_allowed_link(
    href: &str,
    allowed_roots: &[PathBuf],
    already_used: usize,
    max_total_bytes: usize,
) -> Result<String, Error> {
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

    if allowed_roots.is_empty() {
        return Err(Error::DisallowedStylesheetPath {
            href: sanitize_href(trimmed),
        });
    }

    let rel_path = parse_safe_relative_path(trimmed).ok_or_else(|| Error::DisallowedStylesheetPath {
        href: sanitize_href(trimmed),
    })?;

    for root in allowed_roots {
        let candidate = root.join(&rel_path);
        let Ok(canonical) = std::fs::canonicalize(&candidate) else {
            continue;
        };
        if !canonical.starts_with(root) {
            return Err(Error::DisallowedStylesheetPath {
                href: sanitize_href(trimmed),
            });
        }
        let file = match File::open(&canonical) {
            Ok(file) => file,
            Err(_) => continue,
        };
        let meta = match file.metadata() {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if !meta.is_file() {
            return Err(Error::DisallowedStylesheetPath {
                href: sanitize_href(trimmed),
            });
        }
        return read_bounded_utf8(file, &sanitize_href(trimmed), already_used, max_total_bytes);
    }

    Err(Error::DisallowedStylesheetPath {
        href: sanitize_href(trimmed),
    })
}

/// Returns `true` if `href` is protocol-relative (`//...`) or starts with an RFC 3986 URI scheme
/// (`http:`, `https:`, `file:`, `data:`, `ftp:`, etc.).
pub(crate) fn is_remote_or_scheme_href(href: &str) -> bool {
    if href.starts_with("//") {
        return true;
    }
    let bytes = href.as_bytes();
    let Some(colon) = bytes.iter().position(|&b| b == b':') else {
        return false;
    };
    if colon == 0 {
        return false;
    }
    let scheme = &bytes[..colon];
    scheme[0].is_ascii_alphabetic()
        && scheme[1..]
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// Parses a strictly relative path without `..`, root, prefix, NUL, control characters, or
/// backslashes.
fn parse_safe_relative_path(href: &str) -> Option<PathBuf> {
    if href.contains('\0')
        || href.contains('\\')
        || href.chars().any(char::is_control)
        || href.starts_with('/')
    {
        return None;
    }

    let mut clean = PathBuf::new();
    for comp in Path::new(href).components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => clean.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    if clean.as_os_str().is_empty() {
        return None;
    }
    Some(clean)
}

/// Reads UTF-8 text from an opened regular file without exceeding `max_total_bytes`.
fn read_bounded_utf8(
    file: File,
    label: &str,
    already_used: usize,
    max_total_bytes: usize,
) -> Result<String, Error> {
    let remaining = max_total_bytes.saturating_sub(already_used);
    // Reject eagerly when file metadata already exceeds the remaining budget.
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

        assert!(!is_remote_or_scheme_href("css/base.css"));
        assert!(!is_remote_or_scheme_href("./css/base.css"));
        assert!(!is_remote_or_scheme_href("/etc/passwd"));
    }

    #[test]
    fn rejects_unsafe_relative_paths() {
        assert!(parse_safe_relative_path("../secret.css").is_none());
        assert!(parse_safe_relative_path("css/../../secret.css").is_none());
        assert!(parse_safe_relative_path("/etc/passwd").is_none());
        assert!(parse_safe_relative_path("css\\base.css").is_none());
        assert!(parse_safe_relative_path("css/base.css\0.txt").is_none());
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
}
