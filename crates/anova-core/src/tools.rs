use std::path::{Component, Path, PathBuf};
pub const ALGORITHMS: [(&str, usize); 6] = [
    ("SHA256", 64),
    ("CRC32", 8),
    ("MD5", 32),
    ("SHA1", 40),
    ("SHA512", 128),
    ("BLAKE3", 64),
];
pub fn valid(hex: &str, index: usize) -> bool {
    ALGORITHMS.get(index).is_some_and(|a| a.1 == hex.len())
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn parse_line(line: &str, default: usize) -> Option<(PathBuf, usize, String)> {
    manifest_entry(line, default).ok()
}

pub fn manifest_entry(
    line: &str,
    default: usize,
) -> Result<(PathBuf, usize, String), &'static str> {
    let (name, index, hex) = if let Some((alg, tail)) = line.split_once(" (").filter(|(a, _)| {
        !a.contains(' ') && a.len() < 10 && !a.bytes().all(|b| b.is_ascii_hexdigit())
    }) {
        let (name, hex) = tail.rsplit_once(") = ").ok_or("Malformed BSD entry")?;
        (
            name,
            ALGORITHMS
                .iter()
                .position(|a| a.0.eq_ignore_ascii_case(&alg.replace('-', "")))
                .ok_or("Unsupported BSD algorithm")?,
            hex,
        )
    } else {
        let (hex, tail) = line
            .split_once(' ')
            .ok_or("Expected digest and file name")?;
        (
            tail.strip_prefix([' ', '*'])
                .ok_or("Invalid GNU mode marker")?,
            default,
            hex,
        )
    };
    let p = Path::new(name);
    if !valid(hex, index) {
        return Err("Invalid hex digest or length for selected algorithm");
    }
    (!name.is_empty()
        && !name.contains([':', '\0'])
        && !name.starts_with(['/', '\\'])
        && p.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && !name.split(['/', '\\']).any(|x| x == ".."))
    .then(|| (p.to_owned(), index, hex.to_ascii_lowercase()))
    .ok_or("Unsafe relative path")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(
            parse_line("CRC32 (a b) = ABCDEF00", 0),
            Some(("a b".into(), 1, "abcdef00".into()))
        );
        for bad in ["../a", "C:abc", "/a", "a:stream", "a\\..\\b"] {
            assert!(parse_line(&format!("abcdef00 *{bad}"), 1).is_none())
        }
        assert!(parse_line("abcdef00 *a b", 1).is_some());
        assert!(!valid("zzzzzzzz", 1));
    }
}

#[derive(Default)]
pub struct DuplicateFilter {
    min: u64,
    max: Option<u64>,
    include: Option<regex::Regex>,
    exclude: Option<regex::Regex>,
    extension: Option<String>,
}
impl DuplicateFilter {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let mut result = Self::default();
        for pair in text.split(';').filter(|x| !x.is_empty()) {
            let (key, value) = pair
                .split_once('=')
                .ok_or("Use min=1;max=4096;include=*.txt;exclude=temp*")?;
            match key {
                "min" => result.min = value.parse().map_err(|_| "Invalid minimum bytes")?,
                "max" => result.max = Some(value.parse().map_err(|_| "Invalid maximum bytes")?),
                "ext" => result.extension = Some(value.trim_start_matches('.').to_lowercase()),
                "include" | "exclude" => {
                    let glob = value
                        .split('*')
                        .map(regex::escape)
                        .collect::<Vec<_>>()
                        .join(".*");
                    let re = regex::Regex::new(&format!("(?i)^{glob}$"))
                        .map_err(|_| "Invalid pattern")?;
                    if key == "include" {
                        result.include = Some(re)
                    } else {
                        result.exclude = Some(re)
                    }
                }
                _ => return Err("Unknown duplicate filter"),
            }
        }
        if result.max.is_some_and(|max| max < result.min) {
            return Err("Maximum is smaller than minimum");
        }
        Ok(result)
    }
    pub fn accepts(&self, path: &Path, size: u64) -> bool {
        let n = path.file_name().unwrap_or_default().to_string_lossy();
        size >= self.min
            && self.max.is_none_or(|m| size <= m)
            && self.extension.as_ref().is_none_or(|ext| {
                path.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    == *ext
            })
            && self.include.as_ref().is_none_or(|r| r.is_match(&n))
            && !self.exclude.as_ref().is_some_and(|r| r.is_match(&n))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultState {
    Pending,
    Calculating,
    Completed,
    Matched,
    Mismatched,
    Missing,
    Changed,
    Skipped,
    Failed,
    Cancelled,
}
impl ResultState {
    pub fn problem(self) -> bool {
        matches!(
            self,
            Self::Failed | Self::Changed | Self::Missing | Self::Mismatched | Self::Skipped
        )
    }
}

/// A normalized slice-and-dice strip. None identifies the combined tail.
pub fn strip(weights: impl Iterator<Item = u128>, total: u128) -> Vec<(Option<usize>, f64)> {
    if total == 0 {
        return Vec::new();
    }
    let mut used = 0u128;
    let mut tiles = Vec::new();
    for (i, n) in weights.take(48).enumerate() {
        let n = n.min(total - used);
        if n == 0 || n < total.div_ceil(100) {
            continue;
        }
        tiles.push((Some(i), n as f64 / total as f64));
        used += n
    }
    if used < total {
        tiles.push((None, (total - used) as f64 / total as f64))
    }
    tiles
}
#[test]
fn strip_conserves_area() {
    for n in [0, 1, 48, 49, 1000] {
        let weights: Vec<_> = (0..n).map(|i| i as u128).collect();
        let total = weights.iter().sum();
        let layout = strip(weights.iter().copied(), total);
        assert_eq!(layout, strip(weights.iter().copied(), total));
        assert!(layout.len() <= 49);
        let mut end = 0.;
        for (_, width) in layout {
            assert!(width > 0.);
            end += width;
            assert!(end <= 1.00000001)
        }
        assert!((end - if total == 0 { 0. } else { 1. }).abs() < 1e-8);
    }
}
