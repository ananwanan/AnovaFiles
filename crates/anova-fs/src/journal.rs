use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
#[derive(Serialize, Deserialize)]
pub(crate) struct Journal {
    version: u8,
    rows: VecDeque<String>,
    active: Option<String>,
    #[serde(default)]
    tools: std::collections::BTreeMap<u64, String>,
}
impl Default for Journal {
    fn default() -> Self {
        Self {
            version: 1,
            rows: Default::default(),
            active: None,
            tools: Default::default(),
        }
    }
}
impl Journal {
    pub fn path() -> io::Result<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("AnovaFiles/tasks.json"))
            .ok_or_else(|| io::Error::other("Missing LOCALAPPDATA"))
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        let file = match fs::File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            x => x?,
        };
        let mut bytes = vec![];
        file.take(32769).read_to_end(&mut bytes)?;
        if bytes.len() > 32768 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut log: Self = serde_json::from_slice(&bytes)?;
        if log.version != 1
            || log.rows.len() > 32
            || log.tools.len() > 32
            || log
                .rows
                .iter()
                .chain(log.active.iter())
                .chain(log.tools.values())
                .any(|s| s.len() > 512 || s.contains(char::is_control))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(name) = log.active.take() {
            log.finish(format!("{name} - Interrupted (outcome unknown)"))
        }
        for (_, name) in std::mem::take(&mut log.tools) {
            log.record(format!("{name} - Interrupted (outcome unknown)"))
        }
        Ok(log)
    }
    pub fn rows(&self) -> VecDeque<String> {
        self.rows.clone()
    }
    pub fn start(&mut self, name: &str) {
        self.active = Some(name.to_owned())
    }
    pub fn finish(&mut self, row: String) {
        self.active = None;
        self.record(row)
    }
    pub fn tool(&mut self, id: u64, name: String, finished: bool) {
        if finished {
            self.tools.remove(&id);
            self.record(name)
        } else {
            self.tools.insert(id, name);
        }
    }
    fn record(&mut self, row: String) {
        self.rows.push_front(row);
        self.rows.truncate(32)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(self)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}
#[test]
fn recovery() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("tasks.json");
    let mut j = Journal::default();
    for i in 0..40 {
        j.finish(i.to_string())
    }
    j.start("Copy");
    j.save(&path)?;
    fs::write(dir.path().join("unfinished.tmp"), b"{")?;
    let next = Journal::read(&path)?;
    assert_eq!(next.rows.len(), 32);
    assert!(next.rows[0].contains("Interrupted"));
    assert!(next.active.is_none());
    for bad in [b"{".as_slice(), br#"{"version":2,"rows":[]}"#] {
        fs::write(&path, bad)?;
        assert!(Journal::read(&path).is_err())
    }
    Ok(())
}

#[test]
fn tool_and_copy_recover_independently() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("tasks.json");
    let mut log = Journal::default();
    log.start("Copy");
    log.tool(1, "Calculate".into(), false);
    log.tool(2, "Disk Usage".into(), false);
    log.tool(1, "Calculate Completed".into(), true);
    log.save(&path)?;
    let rows = Journal::read(&path)?.rows();
    assert_eq!(rows.len(), 3);
    for name in ["Copy", "Disk Usage"] {
        assert!(
            rows.iter()
                .any(|r| r.starts_with(name) && r.contains("Interrupted"))
        )
    }
    assert!(rows.iter().any(|r| r == "Calculate Completed"));
    Ok(())
}
