//! Optional Everything IPC v1 hints. No reply path is opened or emitted.
use super::*;
use anova_core::search::SearchSink;
use std::{
    cell::RefCell,
    collections::HashSet,
    path::Path,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*,
};
const LIMIT: usize = 128;
const COOKIE: usize = 0x414e4f37;

thread_local! {static REPLY:RefCell<Option<Vec<u8>>>=const{RefCell::new(None)};}
struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: Created and destroyed on this worker thread.
        unsafe {
            let _ = RemoveWindowSubclass(self.0, Some(receiver), 1);
            let _ = DestroyWindow(self.0);
        }
        REPLY.take();
    }
}
unsafe extern "system" fn receiver(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg != WM_COPYDATA {
        // SAFETY: Forward unchanged parameters to the original STATIC procedure.
        return unsafe { DefSubclassProc(h, msg, w, l) };
    }
    if l.0 == 0 {
        return LRESULT(0);
    }
    // SAFETY: Windows marshals synchronous WM_COPYDATA for the duration of this call.
    // Copy only bounded data and parse the untrusted offsets outside the callback.
    unsafe {
        let data = &*(l.0 as *const COPYDATASTRUCT);
        if data.dwData != COOKIE || data.lpData.is_null() || !(28..=1048576).contains(&data.cbData)
        {
            return LRESULT(0);
        }
        REPLY.set(Some(
            std::slice::from_raw_parts(data.lpData.cast(), data.cbData as usize).to_vec(),
        ));
    }
    LRESULT(1)
}
fn parse(bytes: &[u8], root: &Path) -> Option<HashSet<OsString>> {
    let word = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?) as usize);
    let n = word(20)?;
    if n > LIMIT || word(24)? != 0 || bytes.len() < 28 + 12 * n {
        return None;
    }
    let mut dirs = HashSet::new();
    for i in 0..n {
        let start = word(28 + i * 12 + 8)?;
        if start < 28 + 12 * n || start % 2 != 0 {
            return None;
        }
        let mut units = vec![];
        let mut end = false;
        for pair in bytes.get(start..)?.as_chunks::<2>().0.iter().take(32768) {
            let u = u16::from_le_bytes([pair[0], pair[1]]);
            if u == 0 {
                end = true;
                break;
            }
            units.push(u)
        }
        if !end {
            return None;
        }
        let parent = PathBuf::from(OsString::from_wide(&units));
        if let Ok(rest) = parent.strip_prefix(root)
            && let Some(std::path::Component::Normal(dir)) = rest.components().next()
        {
            dirs.insert(dir.to_owned());
        }
    }
    Some(dirs)
}
pub(crate) fn hints(
    root: &Path,
    pattern: &str,
    sink: &dyn SearchSink,
) -> Option<HashSet<OsString>> {
    query_instance(root, pattern, sink, w!("EVERYTHING_TASKBAR_NOTIFICATION"))
}
fn query_instance(
    root: &Path,
    pattern: &str,
    sink: &dyn SearchSink,
    class: PCWSTR,
) -> Option<HashSet<OsString>> {
    if pattern.is_empty()
        || !pattern
            .chars()
            .all(|c| c.is_alphanumeric() || "_-.".contains(c))
    {
        return None;
    }
    let text = root.to_str()?;
    if text.as_bytes().get(1) != Some(&b':') || text.contains(['"', '\0']) || text.len() > 4096 {
        return None;
    }
    let query = format!(
        "path:\"{}\\\" \"{}\"\0",
        text.trim_end_matches('\\'),
        pattern
    );
    let deadline = Instant::now() + Duration::from_millis(200);
    // SAFETY: The worker owns its message-only window and stack request buffers.
    // SendMessageTimeoutW marshals WM_COPYDATA synchronously across processes.
    // No handle or pointer from the response escapes the callback.
    unsafe {
        let server = FindWindowW(class, None).ok()?;
        let send = |msg, key, param| {
            let mut value = 0;
            let remaining = deadline
                .checked_duration_since(Instant::now())?
                .as_millis()
                .clamp(1, 60) as u32;
            if sink.cancelled()
                || SendMessageTimeoutW(
                    server,
                    msg,
                    WPARAM(key),
                    LPARAM(param),
                    SMTO_ABORTIFHUNG,
                    remaining,
                    Some(&mut value),
                )
                .0 == 0
            {
                None
            } else {
                Some(value)
            }
        };
        if send(WM_USER, 0, 0)? != 1 || send(WM_USER, 1, 0)? < 4 || send(WM_USER, 401, 0)? != 1 {
            return None;
        }
        let host = Host(
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .ok()?,
        );
        SetWindowSubclass(host.0, Some(receiver), 1, 0).ok().ok()?;
        let mut bytes: Vec<u8> = [host.0.0 as u32, COOKIE as u32, 0, 0, LIMIT as u32]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        bytes.extend(query.encode_utf16().flat_map(u16::to_le_bytes));
        let packet = COPYDATASTRUCT {
            dwData: 2,
            cbData: bytes.len() as u32,
            lpData: bytes.as_mut_ptr().cast(),
        };
        if send(WM_COPYDATA, host.0.0 as usize, (&raw const packet) as isize)? == 0 {
            return None;
        }
        while Instant::now() < deadline && !sink.cancelled() {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, Some(host.0), 0, 0, PM_REMOVE);
            if let Some(reply) = REPLY.take() {
                return parse(&reply, root);
            }
            std::thread::sleep(Duration::from_millis(2))
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Probe;
    impl SearchSink for Probe {
        fn cancelled(&self) -> bool {
            false
        }
        fn visit(&mut self, _: Result<Option<anova_core::FileEntry>, FilesystemError>) -> bool {
            false
        }
    }
    #[test]
    fn absent_instance_returns_no_priorities() {
        let dirs = query_instance(
            Path::new(r"C:\"),
            "sample",
            &Probe,
            w!("Anova.Missing.IPC.Test.8375"),
        )
        .unwrap_or_default();
        assert!(dirs.is_empty());
    }
    #[test]
    fn malformed() {
        for n in 0..128 {
            assert!(parse(&vec![255; n], Path::new("C:\\")).is_none())
        }
        assert!(hints(Path::new("C:\\"), "a|b", &Probe).is_none())
    }
    #[test]
    #[ignore = "Requires Everything with the temporary root indexed"]
    fn live() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let sub = dir.path().join("child");
        std::fs::create_dir(&sub)?;
        std::fs::write(sub.join("m7probe.txt"), [])?;
        let root = std::fs::canonicalize(dir.path())?;
        let root = Path::new(root.to_str().unwrap().trim_start_matches(r"\\?\"));
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(300));
            let result = hints(root, "m7probe", &Probe);
            println!("Reply count {:?}", result.as_ref().map(HashSet::len));
            if result.is_some_and(|v| v.contains(std::ffi::OsStr::new("child"))) {
                return Ok(());
            }
        }
        panic!("No matching index hint")
    }
}
