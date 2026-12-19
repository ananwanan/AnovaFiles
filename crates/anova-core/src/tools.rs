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
    let (name, index, hex) = if let Some((alg, tail)) = line.split_once(" (").filter(|(a, _)| {
        !a.contains(' ') && a.len() < 10 && !a.bytes().all(|b| b.is_ascii_hexdigit())
    }) {
        let (name, hex) = tail.rsplit_once(") = ")?;
        (
            name,
            ALGORITHMS
                .iter()
                .position(|a| a.0.eq_ignore_ascii_case(&alg.replace('-', "")))?,
            hex,
        )
    } else {
        let (hex, tail) = line.split_once(' ')?;
        (tail.strip_prefix([' ', '*'])?, default, hex)
    };
    let p = Path::new(name);
    (valid(hex, index)
        && !name.is_empty()
        && !name.contains([':', '\0'])
        && !name.starts_with(['/', '\\'])
        && p.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && !name.split(['/', '\\']).any(|x| x == ".."))
    .then(|| (p.to_owned(), index, hex.to_ascii_lowercase()))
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
