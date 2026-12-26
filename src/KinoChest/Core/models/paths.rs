//! A video's path inside its library, and paths typed or pasted into the search box.
use super::*;

/// Reject an invalid key as a whole. Dropping individual components can silently
/// turn a bad catalogue entry into a different file or the library directory.
pub fn valid_library_key(key: &str) -> bool {
    !key.contains('\0') && key.split('/').all(|part| {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        matches!(Path::new(part).components().next(), Some(Component::Normal(name)) if name == part)
    })
}

/// A video's path as it is pasted into the search box, without what copying it added: a terminal
/// puts it in quotes, and some file managers copy an address such as `file:///films/Heat.mkv`. Do
/// not strip quotation marks from an ordinary title, or turn "" into an empty search.
pub(crate) fn unquote_video_search(query: &str) -> Cow<'_, str> {
    let query = query.trim();
    let quoted = ['"', '\'']
        .into_iter()
        .find_map(|mark| query.strip_prefix(mark)?.strip_suffix(mark));
    if let Some(name) = quoted.filter(|name| video_search_name(name)) {
        return Cow::Borrowed(name);
    }
    match file_address(query).filter(|path| video_search_name(path)) {
        Some(path) => Cow::Owned(path),
        None => Cow::Borrowed(query),
    }
}

/// The path that a `file://` address gives. The name of a computer can come before it.
fn file_address(text: &str) -> Option<String> {
    let address = text.strip_prefix("file://")?;
    let mut rest = address.get(address.find('/')?..)?.as_bytes();
    let mut path = Vec::with_capacity(rest.len());
    while let Some((&byte, after)) = rest.split_first() {
        let escaped = (byte == b'%')
            .then(|| after.first_chunk::<2>())
            .flatten()
            .and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok());
        match escaped {
            Some(byte) => {
                path.push(byte);
                rest = &after[2..];
            }
            None => {
                path.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8(path).ok()
}

pub(crate) fn video_search_name(text: &str) -> bool {
    parser::video_extension(Path::new(text.trim_end_matches('/'))) != parser::VideoExtension::No
}

/// A path is an identity lookup. A plain filename remains searchable in
/// every folder, and a slash in a title does not turn it into a path.
pub(crate) fn is_video_path_query(query: &str) -> bool {
    let query = unquote_video_search(query);
    query.contains('/') && video_search_name(&query)
}

/// Resolve against the entire catalogue or review before any view filters.
/// Never fall back to the basename when the pasted path is absent, outside
/// the active library or ambiguous. Do not open or canonicalise user input.
pub(crate) fn pasted_file<K: AsRef<str>>(
    query: &str,
    root: &str,
    keys: impl IntoIterator<Item = K>,
) -> Option<K> {
    let path = unquote_video_search(query);
    if path.ends_with('/') || !is_video_path_query(&path) {
        return None;
    }
    // Lower case only. Text search's Unicode folding can merge distinct
    // paths (for example Straße and Strasse).
    let folded = path.to_lowercase();
    let library = root.to_lowercase();
    let key = if path.starts_with('/') {
        if library.is_empty() {
            return None;
        }
        folded
            .strip_prefix(library.trim_end_matches('/'))?
            .strip_prefix('/')?
    } else {
        folded.as_str()
    };
    if !valid_library_key(key) {
        return None;
    }
    // A folder can contain both Case.mkv and case.mkv. Prefer the exact
    // spelling, otherwise require a single candidate.
    let mut candidate = None;
    let mut ambiguous = false;
    for entry in keys {
        let file = entry.as_ref();
        if file.to_lowercase() != key {
            continue;
        }
        if path
            .strip_suffix(file)
            .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('/'))
        {
            return Some(entry);
        }
        ambiguous |= candidate.is_some();
        candidate = Some(entry);
    }
    candidate.filter(|_| !ambiguous)
}

pub fn library_path(folder: &Path, key: &str) -> PathBuf {
    if !valid_library_key(key) {
        return PathBuf::new();
    }
    let mut path = folder.to_path_buf();
    for part in key.split('/') {
        path.push(part);
    }
    path
}
