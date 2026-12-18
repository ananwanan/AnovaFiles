//! Pure, deterministic sibling rename planning. No filesystem access.
use regex::{Regex, RegexBuilder};
use std::{
    collections::HashMap,
    fmt,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameCandidate {
    pub path: PathBuf,
    pub is_dir: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameScope {
    Filename,
    Extension,
    Full,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameRule {
    pub enabled: bool,
    pub scope: RenameScope,
    pub pattern: RenamePattern,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenamePattern {
    Replace {
        find: String,
        with: String,
        case_sensitive: bool,
        all: bool,
        regex: bool,
    },
    Prefix(String),
    Suffix(String),
    Insert {
        position: usize,
        text: String,
    },
    RemoveFirst(usize),
    RemoveLast(usize),
    RemoveRange {
        start: usize,
        count: usize,
    },
    Trim,
    Uppercase,
    Lowercase,
    Capitalize,
    Number {
        start: i64,
        step: i64,
        width: usize,
        position: usize,
        separator: String,
    },
    Template(String),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameConflict {
    Invalid(String),
    Duplicate,
    Existing,
}
impl fmt::Display for RenameConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid(s) => s,
            Self::Duplicate => "Duplicate destination",
            Self::Existing => "Destination already exists",
        })
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamePlanEntry {
    pub path: PathBuf,
    pub original: String,
    pub new_name: String,
    pub conflict: Option<RenameConflict>,
    /// Index of the source occupying this destination (including case-only self).
    pub dependency: Option<usize>,
}
impl RenamePlanEntry {
    pub fn changed(&self) -> bool {
        self.new_name != self.original
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamePlan {
    pub entries: Vec<RenamePlanEntry>,
}
impl RenamePlan {
    pub fn can_apply(&self) -> bool {
        self.entries.iter().all(|r| r.conflict.is_none())
            && self.entries.iter().any(RenamePlanEntry::changed)
    }
}

pub fn validate_name(s: &str) -> Result<(), String> {
    if s.is_empty()
        || s.ends_with(['.', ' '])
        || s.chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return Err("Empty name, forbidden character or trailing space/dot".into());
    }
    if s.encode_utf16().count() > 255 {
        return Err("Name exceeds 255 UTF-16 units".into());
    }
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "AUX" | "CON" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    }) {
        return Err("Reserved Windows device name".into());
    }
    Ok(())
}

fn split(s: &str, dir: bool) -> (&str, &str) {
    if !dir
        && let Some((stem, ext)) = s.rsplit_once('.')
        && !stem.is_empty()
    {
        return (stem, ext);
    }
    (s, "")
}
fn offset(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)
}
struct Input<'a> {
    name: &'a str,
    ext: &'a str,
    parent: &'a str,
    date: &'a str,
    index: usize,
}

fn template(mut rest: &str, row: &Input) -> Result<String, String> {
    let mut out = String::new();
    while let Some((prefix, tail)) = rest.split_once('{') {
        if prefix.contains('}') {
            return Err("Unexpected }".into());
        }
        out.push_str(prefix);
        let (token, after) = tail.split_once('}').ok_or("Missing }")?;
        match token {
            "name" => out.push_str(row.name),
            "ext" if row.ext.is_empty() && prefix.ends_with('.') => {
                out.pop();
            }
            "ext" => out.push_str(row.ext),
            "parent" => out.push_str(row.parent),
            "date" => out.push_str(row.date),
            "index" => out.push_str(&(row.index + 1).to_string()),
            _ => {
                let width = token
                    .strip_prefix("index:")
                    .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|v| (1..=255).contains(v))
                    .ok_or("Unknown template token or invalid index width")?;
                out.push_str(&format!("{:0width$}", row.index + 1));
            }
        }
        if out.len() > 4096 {
            return Err("Template output exceeds limit".into());
        }
        rest = after;
    }
    if rest.contains('}') {
        return Err("Unexpected }".into());
    }
    out.push_str(rest);
    Ok(out)
}

struct Compiled<'a> {
    rule: &'a RenameRule,
    re: Option<Regex>,
}
impl<'a> Compiled<'a> {
    fn new(rule: &'a RenameRule) -> Result<Self, String> {
        use RenamePattern::*;
        let mut re = None;
        match &rule.pattern {
            Replace {
                find,
                case_sensitive,
                regex,
                with,
                ..
            } => {
                if find.is_empty() || find.len() > 4096 || with.len() > 4096 {
                    return Err("Enter search text and limit fields to 4096 bytes".into());
                }
                let expr = if *regex {
                    find.clone()
                } else {
                    regex::escape(find)
                };
                re = Some(
                    RegexBuilder::new(&expr)
                        .case_insensitive(!case_sensitive)
                        .size_limit(1 << 20)
                        .build()
                        .map_err(|e| e.to_string())?,
                );
            }
            Number {
                width, separator, ..
            } if *width > 255 || separator.len() > 4096 => {
                return Err("Number width or separator too long".into());
            }
            Prefix(s) | Suffix(s) | Template(s) | Insert { text: s, .. } if s.len() > 4096 => {
                return Err("Rule exceeds 4096 bytes".into());
            }
            Template(s) => {
                template(
                    s,
                    &Input {
                        name: "",
                        ext: "",
                        parent: "",
                        index: 0,
                        date: "",
                    },
                )?;
            }
            _ => {}
        }
        Ok(Self { rule, re })
    }
    fn apply(&self, s: &str, row: &Input) -> Result<String, String> {
        use RenamePattern::*;
        Ok(match &self.rule.pattern {
            Replace {
                with, all, regex, ..
            } => {
                let mut out = String::new();
                let mut end = 0;
                for caps in self
                    .re
                    .as_ref()
                    .ok_or("Missing expression")?
                    .captures_iter(s)
                {
                    let m = caps.get(0).ok_or("Missing match")?;
                    out.push_str(&s[end..m.start()]);
                    if *regex {
                        caps.expand(with, &mut out)
                    } else {
                        out.push_str(with)
                    }
                    if out.len() > 4096 {
                        return Err("Replacement exceeds limit".into());
                    }
                    end = m.end();
                    if !all {
                        break;
                    }
                }
                out.push_str(&s[end..]);
                out
            }
            Prefix(t) => format!("{t}{s}"),
            Suffix(t) => format!("{s}{t}"),
            Insert { position, text } => {
                let mut out = s.to_owned();
                out.insert_str(offset(s, *position), text);
                out
            }
            RemoveFirst(n) => s[offset(s, *n)..].to_owned(),
            RemoveLast(n) => s[..offset(s, s.chars().count().saturating_sub(*n))].to_owned(),
            RemoveRange { start, count } => format!(
                "{}{}",
                &s[..offset(s, *start)],
                &s[offset(s, start.saturating_add(*count))..]
            ),
            Trim => s.trim().to_owned(),
            Uppercase => s.to_uppercase(),
            Lowercase => s.to_lowercase(),
            Capitalize => {
                let mut c = s.chars();
                match c.next() {
                    None => String::new(),
                    Some(first) => format!("{}{}", first.to_uppercase(), c.as_str().to_lowercase()),
                }
            }
            Number {
                start,
                step,
                width,
                position,
                separator,
            } => {
                let n = i64::try_from(i128::from(*start) + i128::from(*step) * row.index as i128)
                    .map_err(|_| "Number overflow")?;
                let (a, b) = s.split_at(offset(s, *position));
                if a.is_empty() && !b.is_empty() {
                    format!("{n:0width$}{separator}{b}")
                } else if !a.is_empty() {
                    format!("{a}{separator}{n:0width$}{b}")
                } else {
                    format!("{n:0width$}")
                }
            }
            Template(t) => template(t, row)?,
        })
    }
}

pub fn build_plan(
    mut candidates: Vec<RenameCandidate>,
    rules: &[RenameRule],
    mut cancelled: impl FnMut() -> bool,
) -> Result<RenamePlan, String> {
    if cancelled() {
        return Err("Cancelled".into());
    }
    if rules.len() > 128 {
        return Err("Limit of 128 rules".into());
    }
    let compiled = rules
        .iter()
        .filter(|r| r.enabled)
        .map(Compiled::new)
        .collect::<Result<Vec<_>, _>>()?;
    let date = chrono::Utc::now().date_naive().to_string();
    candidates.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    let mut entries = Vec::with_capacity(candidates.len());
    for (index, RenameCandidate { path, is_dir }) in candidates.into_iter().enumerate() {
        if cancelled() {
            return Err("Cancelled".into());
        }
        let original = leaf(&path)?;
        let (name, ext) = split(&original, is_dir);
        let parent = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|v| v.to_str())
            .unwrap_or("");
        let row = Input {
            name,
            ext,
            parent,
            date: &date,
            index,
        };
        let mut current = original.clone();
        let mut conflict = None;
        for rule in &compiled {
            let (stem, ext) = split(&current, is_dir);
            let scope = rule.rule.scope;
            if is_dir && scope == RenameScope::Extension {
                continue;
            }
            let part = match scope {
                RenameScope::Filename => stem,
                RenameScope::Extension => ext,
                RenameScope::Full => &current,
            };
            match rule.apply(part, &row) {
                Ok(value) if value.len() <= 4096 => {
                    current = match scope {
                        RenameScope::Filename if !ext.is_empty() => format!("{value}.{ext}"),
                        RenameScope::Extension if !value.is_empty() => format!("{stem}.{value}"),
                        RenameScope::Extension => stem.to_owned(),
                        _ => value,
                    }
                }
                res => {
                    conflict = Some(RenameConflict::Invalid(
                        res.err()
                            .unwrap_or_else(|| "Rule output exceeds limit".into()),
                    ));
                    current.clear();
                    break;
                }
            }
        }
        entries.push(RenamePlanEntry {
            path,
            original,
            new_name: current,
            conflict,
            dependency: None,
        });
    }
    analyze(entries, cancelled)
}
fn leaf(p: &Path) -> Result<String, String> {
    let s = p
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Unsupported native filename")?;
    validate_name(s)?;
    Ok(s.into())
}
pub fn build_explicit(
    mut pairs: Vec<(PathBuf, String)>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<RenamePlan, String> {
    pairs.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut entries = Vec::with_capacity(pairs.len());
    for (path, new_name) in pairs {
        if cancelled() {
            return Err("Cancelled".into());
        }
        entries.push(RenamePlanEntry {
            original: leaf(&path)?,
            path,
            new_name,
            conflict: None,
            dependency: None,
        })
    }
    analyze(entries, cancelled)
}
fn analyze(
    mut entries: Vec<RenamePlanEntry>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<RenamePlan, String> {
    let mut sources = HashMap::with_capacity(entries.len());
    let mut targets = HashMap::with_capacity(entries.len());
    let parent = entries
        .first()
        .and_then(|e| e.path.parent())
        .ok_or("Select at least one local file or folder")?;
    let base = parent
        .to_str()
        .ok_or("Unsupported native path")?
        .encode_utf16()
        .count()
        + 1;
    for (i, e) in entries.iter().enumerate() {
        if cancelled() {
            return Err("Cancelled".into());
        }
        if e.path.parent() != Some(parent) {
            return Err("Choose siblings from one directory".into());
        }
        if sources.insert(e.original.to_uppercase(), i).is_some() {
            return Err("Ambiguous source names".into());
        }
    }
    for i in 0..entries.len() {
        if cancelled() {
            return Err("Cancelled".into());
        }
        let e = &mut entries[i];
        if e.conflict.is_some() {
            continue;
        }
        if let Err(reason) = validate_name(&e.new_name) {
            e.conflict = Some(RenameConflict::Invalid(reason));
            continue;
        }
        if base + e.new_name.encode_utf16().count() > 32760 {
            e.conflict = Some(RenameConflict::Invalid("Path too long".into()));
            continue;
        }
        let key = e.new_name.to_uppercase();
        if e.changed() {
            e.dependency = sources.get(&key).copied()
        }
        if let Some(previous) = targets.insert(key, i) {
            e.conflict = Some(RenameConflict::Duplicate);
            entries[previous].conflict = Some(RenameConflict::Duplicate);
        }
    }
    Ok(RenamePlan { entries })
}

#[cfg(test)]
mod tests {
    use super::*;
    use RenamePattern::*;
    use RenameScope::*;
    fn candidate(name: &str) -> RenameCandidate {
        RenameCandidate {
            path: Path::new("photos").join(name),
            is_dir: false,
        }
    }
    fn rule(pattern: RenamePattern, scope: RenameScope) -> RenameRule {
        RenameRule {
            pattern,
            scope,
            enabled: true,
        }
    }
    fn edit(source: &str, pattern: RenamePattern, scope: RenameScope) -> String {
        let plan = build_plan(vec![candidate(source)], &[rule(pattern, scope)], || false).unwrap();
        assert_eq!(plan.entries[0].conflict, None);
        plan.entries[0].new_name.clone()
    }
    #[test]
    fn literal_and_captures() {
        let replace = |find: &str, with: &str, regex, all| Replace {
            find: find.into(),
            with: with.into(),
            case_sensitive: false,
            all,
            regex,
        };
        assert_eq!(
            edit("a.b.A", replace(".", "$1", false, true), Full),
            "a$1b$1A"
        );
        assert_eq!(
            edit("a.b.A", replace("A", "b", false, false), Full),
            "b.b.A"
        );
        assert_eq!(
            edit(
                "冬42.png",
                replace(r"(.)(\d+)", "$2-$1", true, true),
                Filename
            ),
            "42-冬.png"
        );
        assert!(
            build_plan(
                vec![candidate("a")],
                &[rule(replace("(", "", true, true), Full)],
                || false
            )
            .is_err()
        );
    }
    #[test]
    fn unicode_and_scopes() {
        assert_eq!(
            edit(
                "冬の☃😀.txt",
                Insert {
                    position: 3,
                    text: "X".into()
                },
                Filename
            ),
            "冬の☃X😀.txt"
        );
        assert_eq!(
            edit("冬の☃😀.txt", RemoveRange { start: 1, count: 2 }, Filename),
            "冬😀.txt"
        );
        assert_eq!(edit("😀abc", RemoveFirst(1), Full), "abc");
        assert_eq!(edit("abc😀", RemoveLast(1), Full), "abc");
        assert_eq!(edit(".env", Uppercase, Filename), ".ENV");
        assert_eq!(edit("A.Tar.GZ", Lowercase, Extension), "A.Tar.gz");
        assert_eq!(edit("A.Tar.GZ", Lowercase, Filename), "a.tar.GZ");
        assert_eq!(edit("a", Suffix("txt".into()), Extension), "a.txt");
        assert_eq!(edit("  hI.txt", Trim, Filename), "hI.txt");
        assert_eq!(edit("hI", Capitalize, Full), "Hi");
        let mut dir = candidate("sub.dir");
        dir.is_dir = true;
        let p = build_plan(
            vec![dir],
            &[rule(Uppercase, Filename), rule(Lowercase, Extension)],
            || false,
        )
        .unwrap();
        assert_eq!(p.entries[0].new_name, "SUB.DIR");
    }
    #[test]
    fn templates_and_numbering() {
        for invalid in ["{bad}", "{index:9999}", "{", "}", "{index:-4}"] {
            assert!(
                build_plan(
                    vec![candidate("x")],
                    &[rule(Template(invalid.into()), Full)],
                    || false
                )
                .is_err()
            )
        }
        assert_eq!(
            edit(
                "plain",
                Template("{parent}_{name}_{index:04}.{ext}".into()),
                Full
            ),
            "photos_plain_0001"
        );
        assert_eq!(
            edit("x.tar.gz", Template("{name}_{index}.{ext}".into()), Full),
            "x.tar_1.gz"
        );
        let number = |start| {
            rule(
                Number {
                    start,
                    step: -2,
                    width: 4,
                    position: 0,
                    separator: "_".into(),
                },
                Filename,
            )
        };
        let plan = |n| {
            build_plan(
                vec![candidate("b.png"), candidate("a.jpg")],
                &[number(n), rule(Uppercase, Filename)],
                || false,
            )
            .unwrap()
        };
        let p = plan(4);
        assert_eq!(p.entries[0].new_name, "0004_A.jpg");
        assert_eq!(p.entries[1].new_name, "0002_B.png");
        assert!(!plan(i64::MIN).can_apply());
    }
    #[test]
    fn reject_windows_ambiguities() {
        for s in [
            "",
            ".",
            "..",
            "a. ",
            "a.",
            "a:b",
            r"C:\temp",
            r"../escape",
            "?",
            "a\n",
            "con.txt",
            "LPT²",
            "COM1 .txt",
            "NUL",
            "CONOUT$",
        ] {
            assert!(validate_name(s).is_err(), "{s}");
        }
        assert!(validate_name(&"😀".repeat(128)).is_err());
        assert!(validate_name(&"a".repeat(255)).is_ok());
    }
    #[test]
    fn dependencies_and_duplicates() {
        let plan = |names: &[&str]| {
            build_explicit(
                ["a", "b", "c"]
                    .into_iter()
                    .zip(names)
                    .map(|(s, n)| (candidate(s).path, (*n).into()))
                    .collect(),
                || false,
            )
            .unwrap()
        };
        let graph = |names: &[&str]| {
            plan(names)
                .entries
                .into_iter()
                .map(|e| e.dependency)
                .collect::<Vec<_>>()
        };
        assert_eq!(graph(&["b", "c", "a"]), [Some(1), Some(2), Some(0)]);
        assert_eq!(graph(&["b", "a"]), [Some(1), Some(0)]);
        assert_eq!(graph(&["b", "c", "d"]), [Some(1), Some(2), None]);
        assert_eq!(graph(&["A"]), [Some(0)]);
        assert!(
            plan(&["x", "X", "x"])
                .entries
                .iter()
                .all(|e| e.conflict == Some(RenameConflict::Duplicate))
        );
        assert!(!plan(&["a"]).can_apply());
    }
    fn dataset(n: usize) -> Vec<RenameCandidate> {
        (0..n)
            .rev()
            .map(|i| candidate(&format!("photo_{i:06}.jpg")))
            .collect()
    }
    #[test]
    fn large_and_cancelled() {
        let rules = [rule(Prefix("new-".into()), Filename)];
        let p = build_plan(dataset(10000), &rules, || false).unwrap();
        assert!(p.can_apply());
        assert_eq!(p.entries[0].new_name, "new-photo_000000.jpg");
        let mut count = 0;
        assert!(
            build_plan(dataset(1000), &rules, || {
                count += 1;
                count == 100
            })
            .is_err()
        );
    }
    #[test]
    #[ignore = "release timing probe"]
    fn scale() {
        use std::time::Instant;
        let rule = rule(Prefix("new-".into()), Filename);
        let c = Compiled::new(&rule).unwrap();
        for n in [100, 1000, 10000, 100000] {
            let input = dataset(n);
            let start = Instant::now();
            let entries = input
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let original = leaf(&item.path).unwrap();
                    let (name, ext) = split(&original, false);
                    let row = Input {
                        name,
                        ext,
                        index,
                        parent: "photos",
                        date: "2026-12-18",
                    };
                    let new_name = format!("{}.{ext}", c.apply(name, &row).unwrap());
                    RenamePlanEntry {
                        path: item.path.clone(),
                        original,
                        new_name,
                        dependency: None,
                        conflict: None,
                    }
                })
                .collect();
            let generate = start.elapsed();
            let start = Instant::now();
            let p = analyze(entries, || false).unwrap();
            let conflicts = start.elapsed();
            assert!(p.can_apply());
            drop(p);
            let start = Instant::now();
            let p = build_plan(input, std::slice::from_ref(&rule), || false).unwrap();
            let full = start.elapsed();
            assert!(p.can_apply());
            let mut polls = 0;
            let mut triggered = None;
            let input = dataset(n);
            let cancelled = build_plan(input, std::slice::from_ref(&rule), || {
                polls += 1;
                if polls == 50 {
                    triggered = Some(Instant::now());
                    true
                } else {
                    false
                }
            });
            assert!(cancelled.is_err());
            println!(
                "{n}: generate {generate:?}, conflicts {conflicts:?}, full {full:?}, cancel {:?}",
                triggered.unwrap().elapsed()
            );
        }
    }
}
