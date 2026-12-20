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

/// Half-open normalized rectangles. The caller supplies at most 48
/// candidates in descending weight order, plus a possible aggregate tail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub row: Option<usize>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Tile {
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

pub fn treemap(weights: &[(usize, u128)], total: u128, aspect: f64) -> Vec<Tile> {
    let parts = strip(weights.iter().map(|p| p.1), total);
    let mut tiles = Vec::with_capacity(parts.len());
    if parts.is_empty() {
        return tiles;
    }
    let mut todo = vec![(
        parts.as_slice(),
        Tile {
            row: None,
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        },
    )];
    while let Some((slice, rect)) = todo.pop() {
        if slice.len() == 1 {
            tiles.push(Tile {
                row: slice[0].0.map(|i| weights[i].0),
                ..rect
            });
            continue;
        }
        let sum = slice.iter().map(|p| p.1).sum::<f64>();
        let mut cut = 1;
        let mut left = slice[0].1;
        while cut + 1 < slice.len()
            && (sum / 2. - left).abs() > (sum / 2. - left - slice[cut].1).abs()
        {
            left += slice[cut].1;
            cut += 1;
        }
        let (mut a, mut b) = (rect, rect);
        if rect.width * aspect >= rect.height {
            a.width *= left / sum;
            b.x += a.width;
            b.width -= a.width;
        } else {
            a.height *= left / sum;
            b.y += a.height;
            b.height -= a.height;
        }
        todo.push((&slice[cut..], b));
        todo.push((&slice[..cut], a));
    }
    tiles
}

#[test]
fn layout_is_bounded_and_hit_testable() {
    for aspect in [0.4, 1., 8., 20.] {
        for count in [0, 1, 8, 48, 100, 1000] {
            let data: Vec<_> = (0..count).map(|i| (i, (count - i - 1) as u128)).collect();
            let sum = data.iter().map(|p| p.1).sum();
            let tiles = treemap(&data, sum, aspect);
            assert_eq!(tiles, treemap(&data, sum, aspect));
            if sum == 0 {
                assert!(tiles.is_empty());
                continue;
            }
            assert!(tiles.len() <= 49);
            let area = tiles.iter().map(|t| t.width * t.height).sum::<f64>();
            assert!((area - 1.).abs() < 1e-9);
            for (i, a) in tiles.iter().enumerate() {
                assert!(
                    a.x >= 0.
                        && a.y >= 0.
                        && a.x + a.width <= 1.0000001
                        && a.y + a.height <= 1.0000001
                );
                assert!(a.contains(a.x + a.width / 2., a.y + a.height / 2.));
                if let Some(row) = a.row {
                    assert!((a.width * a.height - data[row].1 as f64 / sum as f64).abs() < 1e-9);
                }
                for b in &tiles[..i] {
                    assert!(
                        a.x >= b.x + b.width - 1e-9
                            || b.x >= a.x + a.width - 1e-9
                            || a.y >= b.y + b.height - 1e-9
                            || b.y >= a.y + a.height - 1e-9
                    );
                }
            }
        }
    }
}
