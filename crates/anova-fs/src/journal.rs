use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::fs;
use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
};
#[derive(Serialize, Deserialize)]
pub(crate) struct Journal {
    #[serde(skip)]
    previous: Option<Vec<u8>>,
    version: u8,
    rows: VecDeque<String>,
    active: Option<String>,
    #[serde(default)]
    tools: std::collections::BTreeMap<u64, String>,
}
impl Default for Journal {
    fn default() -> Self {
        Self {
            previous: None,
            version: 1,
            rows: Default::default(),
            active: None,
            tools: Default::default(),
        }
    }
}
impl Journal {
    pub fn path() -> io::Result<PathBuf> {
        crate::storage::data_directory()
            .map(|p| p.join("tasks.json"))
            .ok_or_else(|| io::Error::other("Missing LOCALAPPDATA"))
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        let Some(bytes) = crate::storage::read_bytes(path, 32768)? else {
            return Ok(Self::default());
        };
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
        log.previous = Some(bytes);
        Ok(log)
    }
    pub fn reset(path: &Path) -> io::Result<Self> {
        Ok(Self {
            previous: crate::storage::read_bytes(path, 32768)?,
            ..Self::default()
        })
    }
    pub fn clear_rows(&mut self) {
        self.rows.clear()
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
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        self.save_with_wait(path, std::thread::sleep)
    }

    fn save_with_wait(
        &mut self,
        path: &Path,
        wait: impl FnMut(std::time::Duration),
    ) -> io::Result<()> {
        let next = serde_json::to_vec(self)?;
        if next.len() > 32768 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        crate::storage::publish(path, &next, self.previous.as_deref(), wait)?;
        self.previous = Some(next);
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

#[test]
fn clear_keeps_active_markers_and_preserves_external_edits() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("tasks.json");
    let mut log = Journal::default();
    log.finish("Past task".into());
    log.tool(1, "Disk Usage".into(), false);
    log.save(&path)?;
    log.clear_rows();
    log.save(&path)?;
    let rows = Journal::read(&path)?.rows();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].starts_with("Disk Usage - Interrupted"));
    fs::write(&path, b"another writer")?;
    log.tool(1, "Finished".into(), true);
    assert!(log.save(&path).is_err());
    assert_eq!(fs::read(&path)?, b"another writer");
    Journal::reset(&path)?.save(&path)?;
    assert!(Journal::read(&path)?.rows().is_empty());
    Ok(())
}

#[test]
fn tool_completion_survives_a_short_lived_reader() -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("tasks.json");
    let mut log = Journal::default();
    log.tool(1, "Disk Usage".into(), false);
    log.save(&path)?;
    // A history observer can briefly prevent replacement on Windows.
    let mut reader = Some(fs::File::open(&path)?);
    log.tool(1, "Disk Usage Completed".into(), true);
    log.save_with_wait(&path, |_| drop(reader.take()))?;
    drop(reader);
    // A permanent conflict must report an error and retain the previous journal.
    let _lock = fs::File::options()
        .read(true)
        .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
        .open(&path)?;
    log.tool(2, "Calculate".into(), false);
    let mut attempts = 0;
    assert!(log.save_with_wait(&path, |_| attempts += 1).is_err());
    assert_eq!(attempts, 6);
    let rows = Journal::read(&path)?.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0], "Disk Usage Completed");
    Ok(())
}
