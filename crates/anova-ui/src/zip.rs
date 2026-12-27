use crate::i18n::tr;
mod dialog;
mod view;
use crate::{Shell, Tokens, chrome::button};
use anova_core::FileEntry;
use anova_fs::archive::Format;
use anova_fs::archive::{ProbeError, Snapshot};
pub(crate) use dialog::Dialog;
use dialog::Prompt;
use gpui::{
    Context, ScrollStrategy, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use std::path::Path;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[derive(Default)]
pub struct Browser {
    pub active: bool,
    path: PathBuf,
    generation: Arc<()>,
    snapshot: Option<Arc<Snapshot>>,
    loading: bool,
    message: String,
    history: Vec<usize>,
    at: usize,
    cursor: usize,
    selected: Arc<HashSet<usize>>,
    hit: Option<Arc<FileEntry>>,
    password: Option<String>,
    prompt: Option<Prompt>,
    filter: String,
    filtered: Option<Arc<Vec<usize>>>,
    project: Option<Arc<()>>,
    scroll: UniformListScrollHandle,
    size: bool,
    reverse: bool,
    grid: bool,
}

impl Browser {
    pub fn title(&self) -> String {
        format!(
            "{} · {}",
            self.format(),
            self.path.file_name().unwrap_or_default().to_string_lossy()
        )
    }
    /// Retire large catalogs outside dispatch. The generation itself and
    /// any credentials belong to the old view and are dropped immediately.
    pub(crate) fn retire(&mut self, cx: &mut Context<Shell>) {
        let old = std::mem::take(self);
        let held = (old.snapshot, old.selected, old.filtered);
        if held.0.is_some() || !held.1.is_empty() || held.2.is_some() {
            cx.background_executor()
                .spawn(async move { drop(held) })
                .detach();
        }
    }
    fn failure(&mut self, error: ProbeError, submitted_password: bool) {
        self.snapshot = None;
        self.selected = Default::default();
        self.password = None;
        self.clear_filter();
        self.message = match error {
            ProbeError::PasswordRequired => {
                self.prompt = Some(Prompt::Unlock);
                tr("This archive requires a password.").into()
            }
            ProbeError::WrongPassword => {
                self.prompt = Some(Prompt::Unlock);
                tr("Check the password or encrypted data. Try again.").into()
            }
            ProbeError::MissingVolume(part) => {
                self.prompt = Some(Prompt::Volume);
                ui_format!("Missing part · {}", "缺少分卷 · {}", part.display())
            }
            ProbeError::Cancelled => tr("Cancelled").into(),
            ProbeError::SourceChanged => {
                tr("Archive or search result changed. Reopen from the folder.").into()
            }
            ProbeError::Invalid(_) if submitted_password => {
                self.prompt = Some(Prompt::Unlock);
                tr("Could not unlock. Check the password and archive integrity.").into()
            }
            ProbeError::Invalid(reason) => ui_format!(
                "Invalid or damaged archive · {reason}",
                "压缩包无效或已损坏 · {reason}"
            ),
            ProbeError::Truncated => tr("Archive truncated or a volume is missing.").into(),
            ProbeError::Unsupported(reason) => ui_format!(
                "Unsupported archive feature · {reason}",
                "不支持此压缩包功能 · {reason}"
            ),
            ProbeError::Limit(reason) => ui_format!(
                "Archive exceeds limits · {reason}",
                "压缩包超出限制 · {reason}"
            ),
            ProbeError::Read(e) | ProbeError::SourceUnavailable(e) => {
                ui_format!("Cannot read archive · {e}", "无法读取压缩包 · {e}")
            }
        };
        if self.prompt.is_none() && self.active {
            self.prompt = Some(Prompt::Message(self.message.clone()));
        }
    }
    fn format(&self) -> &'static str {
        match self.snapshot.as_ref().map(|s| s.format) {
            Some(Format::Zip) => "ZIP",
            Some(Format::SevenZip) => "7z",
            Some(Format::Rar4) => "RAR4",
            Some(Format::Rar5) => "RAR5",
            None => tr("Archive"),
        }
    }
    fn clear_filter(&mut self) {
        self.filter.clear();
        self.filtered = None;
        self.project = None;
    }
    fn single(&self) -> Option<usize> {
        let id = self.row(self.cursor)?;
        (self.selected.len() == 1 && self.selected.contains(&id)).then_some(id)
    }
    pub fn forward(&self) -> bool {
        !self.active && self.snapshot.is_some()
    }
    fn rows(&self) -> &[usize] {
        if let Some(filtered) = &self.filtered {
            return filtered;
        }
        let Some(s) = &self.snapshot else { return &[] };
        let n = &s.nodes[self.history[self.at]];
        if self.size { &n.by_size } else { &n.children }
    }
    fn row(&self, i: usize) -> Option<usize> {
        let rows = self.rows();
        rows.get(if self.reverse {
            rows.len().checked_sub(i + 1)?
        } else {
            i
        })
        .copied()
    }
    fn reset(&mut self) {
        self.cursor = 0;
        self.selected = Default::default();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        if let Some(id) = self.row(0) {
            Arc::make_mut(&mut self.selected).insert(id);
        }
    }
    fn visit(&mut self, id: usize) {
        self.clear_filter();
        self.history.truncate(self.at + 1);
        if self.history.len() == 256 {
            self.history.remove(0);
        }
        self.history.push(id);
        self.at = self.history.len() - 1;
        self.reset();
    }
    fn action(&mut self, key: &str) {
        let len = self.rows().len();
        self.project = None;
        match key {
            "Back" if self.at > 0 => self.at -= 1,
            "Back" => {
                self.active = false;
                return;
            }
            "Forward" if self.at + 1 < self.history.len() => self.at += 1,
            "Up" if self.snapshot.is_none() || self.history[self.at] == 0 => {
                self.active = false;
                return;
            }
            "Up" => {
                if let Some(s) = &self.snapshot {
                    self.visit(s.nodes[self.history[self.at]].parent)
                }
                return;
            }
            "Enter" => {
                if let Some(id) = self.row(self.cursor)
                    && self
                        .snapshot
                        .as_ref()
                        .is_some_and(|s| s.nodes[id].directory)
                {
                    self.visit(id)
                }
                return;
            }
            "All" => {
                self.selected = Arc::new(self.rows().iter().copied().collect());
                return;
            }
            "View" => {
                self.grid = !self.grid;
            }
            "Name" | "Size" => {
                let size = key == "Size";
                self.reverse = self.size == size && !self.reverse;
                self.size = size;
            }
            "Left" | "Right" | "Previous" | "Next" if len > 0 => {
                let step = if self.grid && matches!(key, "Previous" | "Next") {
                    3
                } else {
                    1
                };
                self.cursor = if matches!(key, "Left" | "Previous") {
                    self.cursor.saturating_sub(step)
                } else {
                    (self.cursor + step).min(len - 1)
                };
                self.selected = Arc::new(self.row(self.cursor).into_iter().collect());
                self.scroll.scroll_to_item(
                    self.cursor / if self.grid { 3 } else { 1 },
                    ScrollStrategy::Center,
                );
                return;
            }
            _ => return,
        }
        if matches!(key, "Back" | "Forward") {
            self.clear_filter();
        }
        self.reset()
    }
}

// Limit simultaneous scans and identity checks across all tabs.
static BUSY: AtomicUsize = AtomicUsize::new(0);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::Release);
    }
}

impl Permit {
    fn acquire() -> Option<Self> {
        BUSY.try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < 2).then_some(n + 1)
        })
        .ok()
        .map(|_| Self)
    }
}

/// Suffixes only route an Open command. The decoder checks the actual signature.
pub(crate) fn candidate(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    ["zip", "7z", "rar"]
        .iter()
        .any(|x| ext.eq_ignore_ascii_case(x))
        || (ext == "001"
            && path
                .file_stem()
                .and_then(|s| Path::new(s).extension())
                .is_some_and(|s| s.eq_ignore_ascii_case("7z")))
}
impl Shell {
    pub(crate) fn browse_archive(&mut self, entry: Arc<FileEntry>, cx: &mut Context<Self>) {
        self.open_archive(
            entry.id.0.clone(),
            self.results.is_some().then_some(entry),
            None,
            cx,
        )
    }
    fn open_archive(
        &mut self,
        path: PathBuf,
        hit: Option<Arc<FileEntry>>,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let generation = Arc::new(());
        let weak = Arc::downgrade(&generation);
        let (progress, rx) = async_channel::bounded(1);
        let owner = weak.clone();
        cx.spawn(async move |shell, cx| {
            while let Ok((done, total)) = rx.recv().await {
                if shell
                    .update(cx, |s, cx| {
                        if owner.ptr_eq(&Arc::downgrade(&s.zip.generation))
                            && s.zip.snapshot.is_none()
                            && s.zip.loading
                        {
                            s.zip.message = ui_format!(
                                "Reading archive · indexing {done} of {total}",
                                "正在读取压缩包 · 已索引 {done}/{total}"
                            );
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let browser = Browser {
            active: true,
            path: path.clone(),
            hit: hit.clone(),
            generation,
            loading: true,
            message: tr("Reading archive directory…").into(),
            history: vec![0],
            grid: self.options.grid,
            ..Default::default()
        };
        self.zip.retire(cx);
        self.zip = browser;
        cx.notify();
        cx.spawn(async move |shell, cx| {
            let mut credentials = Some((hit, password));
            let mut snapshot: Option<Arc<Snapshot>> = None;
            let mut progress = Some(progress);
            loop {
                if weak.upgrade().is_none() {
                    break;
                }
                let Some(permit) = Permit::acquire() else {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    continue;
                };
                let token = weak.clone();
                let file = path.clone();
                let old = snapshot.clone();
                let tx = progress.take();
                let (hit, password) = credentials.take().unwrap_or_default();
                let (result, password) = cx
                    .background_executor()
                    .spawn(async move {
                        let _permit = permit;
                        let result = if let Some(s) = old {
                            s.validate().map(|_| s)
                        } else if hit
                            .as_ref()
                            .is_some_and(|entry| anova_fs::check_hit(entry).is_err())
                        {
                            Err(ProbeError::SourceChanged)
                        } else {
                            Snapshot::open_secure(
                                &file,
                                password.as_deref(),
                                || token.upgrade().is_none(),
                                |done, total| {
                                    if let Some(tx) = &tx {
                                        let _ = tx.force_send((done, total));
                                    }
                                },
                            )
                            .map(Arc::new)
                        };
                        (result, password)
                    })
                    .await;
                if weak.upgrade().is_none() {
                    break;
                }
                if snapshot.is_none() || result.is_err() {
                    let done = result.is_err();
                    snapshot = result.as_ref().ok().cloned();
                    if shell
                        .update(cx, |s, cx| {
                            if let Some(p) = s
                                .workspace
                                .tabs
                                .iter_mut()
                                .flat_map(|t| &mut t.panes)
                                .find(|p| weak.ptr_eq(&Arc::downgrade(&p.zip.generation)))
                            {
                                let z = &mut p.zip;
                                z.loading = false;
                                match result {
                                    Ok(data) => {
                                        z.snapshot = Some(data);
                                        z.password = password;
                                        z.message.clear();
                                        z.reset()
                                    }
                                    Err(e) => z.failure(e, password.is_some()),
                                }
                                cx.notify();
                            }
                        })
                        .is_err()
                        || done
                    {
                        break;
                    }
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    fn archive_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use anova_core::preview::Error;
        let z = &self.zip;
        let Some(data) = z.snapshot.clone() else {
            return;
        };
        let Some(node) = z.single().filter(|&id| !data.nodes[id].directory) else {
            return;
        };
        let Some(ordinal) = data.nodes[node].ordinal else {
            return;
        };
        let password = z.password.clone();
        let owner = Arc::downgrade(&z.generation);
        let cancel = self.preview.start_member(owner, node, w, cx);
        cx.notify();
        cx.spawn_in(w, async move |shell, cx| {
            let permit = loop {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                if let Some(p) = Permit::acquire() {
                    break p;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            };
            let flag = cancel.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _permit = permit;
                    let bytes = data
                        .preview(ordinal, password.as_deref(), || {
                            flag.load(Ordering::Acquire)
                        })
                        .map_err(|err| match err {
                            ProbeError::Limit(_) => Error::TooLarge,
                            ProbeError::Cancelled => Error::Cancelled,
                            ProbeError::SourceChanged => Error::Changed,
                            ProbeError::Unsupported(_) => Error::Unsupported,
                            _ => Error::Corrupt,
                        })?;
                    anova_fs::preview::decode_member(&bytes, &flag)
                })
                .await;
            if !cancel.load(Ordering::Acquire) {
                let _ = cx.update(|w, cx| {
                    shell.update(cx, |s, cx| s.preview.finish_member(&cancel, result, w, cx))
                });
            }
        })
        .detach();
    }
    fn filter_archive(&mut self, query: String, cx: &mut Context<Self>) {
        self.archive_projection(Some(query), cx);
    }
    // A filter and a large select-all share the same replaceable pane token.
    fn archive_projection(&mut self, query: Option<String>, cx: &mut Context<Self>) {
        let z = &mut self.zip;
        let Some(data) = z.snapshot.clone() else {
            return;
        };
        let folder = z.history[z.at];
        let size = z.size;
        let old = z.filtered.clone();
        let token = Arc::new(());
        let worker = Arc::downgrade(&token);
        z.project = Some(token);
        cx.notify();
        cx.spawn(async move |shell, cx| {
            let permit = loop {
                if worker.strong_count() == 0 {
                    return;
                }
                if let Some(p) = Permit::acquire() {
                    break p;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
            };
            let token = worker.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _permit = permit;
                    let node = &data.nodes[folder];
                    let rows = if size { &node.by_size } else { &node.children };
                    if let Some(pattern) = query {
                        let key = pattern.to_lowercase();
                        let mut ids = vec![];
                        if !key.is_empty() {
                            for &id in rows {
                                if token.strong_count() == 0 {
                                    return None;
                                }
                                if data.nodes[id].name.to_lowercase().contains(&key) {
                                    ids.push(id)
                                }
                            }
                        }
                        Some(Ok((pattern, Arc::new(ids))))
                    } else {
                        let rows = old.as_deref().unwrap_or(rows);
                        let mut selection = HashSet::with_capacity(rows.len());
                        for &id in rows {
                            if token.strong_count() == 0 {
                                return None;
                            }
                            selection.insert(id);
                        }
                        Some(Err(Arc::new(selection)))
                    }
                })
                .await;
            let Some(result) = result else { return };
            let _ = shell.update(cx, |s, cx| {
                if let Some(z) = s
                    .workspace
                    .tabs
                    .iter_mut()
                    .flat_map(|t| &mut t.panes)
                    .map(|p| &mut p.zip)
                    .find(|z| {
                        z.project
                            .as_ref()
                            .is_some_and(|v| worker.ptr_eq(&Arc::downgrade(v)))
                    })
                {
                    z.project = None;
                    match result {
                        Ok((pattern, ids)) => {
                            z.filtered = (!pattern.is_empty()).then_some(ids);
                            z.filter = pattern;
                            z.reset();
                        }
                        Err(selected) => z.selected = selected,
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn browser() -> Browser {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/validation/m8/catalog.zip");
        Browser {
            active: true,
            snapshot: Some(Arc::new(Snapshot::open(&path, || false).unwrap())),
            history: vec![0],
            ..Default::default()
        }
    }
    #[test]
    fn independent_history_and_read_only_members() {
        let mut first = browser();
        let second = browser();
        first.action("Enter");
        assert_eq!(first.rows().len(), 2);
        first.action("All");
        assert_eq!(first.selected.len(), 2);
        for action in ["Enter", "Delete", "Paste", "Open", "Preview"] {
            first.action(action)
        }
        assert_eq!(first.at, 1);
        assert_eq!(second.at, 0);
        first.action("Back");
        assert_eq!(first.rows().len(), 3);
        first.action("Forward");
        assert_eq!(first.rows().len(), 2);
        first.action("Up");
        first.action("Up");
        assert!(first.forward());
    }
    #[test]
    fn route_multipart_and_case_insensitive_extensions() {
        for name in [
            "a.zip",
            "sample.Rar",
            "sample.part01.rar",
            "data.7Z.001",
            "No name.7z",
        ] {
            assert!(candidate(Path::new(name)), "{name}");
        }
        for name in ["a.zip.exe", "data.001", "data.7z.002", "x.tar.gz", "folder"] {
            assert!(!candidate(Path::new(name)), "{name}");
        }
    }
    #[test]
    fn invalidation_clears_members_filter_and_credentials() {
        let mut view = browser();
        view.password = Some(String::from("fixture"));
        view.filter = "text".into();
        view.filtered = Some(Arc::new(vec![1]));
        view.action("All");
        view.failure(ProbeError::SourceChanged, false);
        assert!(view.snapshot.is_none() && view.password.is_none());
        assert!(view.selected.is_empty() && view.rows().is_empty());
        assert!(view.filter.is_empty() && view.filtered.is_none());
        assert!(!view.forward());
    }
    #[test]
    fn wrong_password_clears_old_view_and_requests_a_retry() {
        let mut view = browser();
        view.password = Some(String::from("fixture"));
        view.action("All");
        view.failure(ProbeError::WrongPassword, true);
        assert!(view.password.is_none());
        assert!(view.selected.is_empty());
        assert!(view.snapshot.is_none());
        assert!(matches!(view.prompt, Some(Prompt::Unlock)));
        assert!(!view.message.contains("fixture"));
    }
    #[test]
    fn replacement_and_close_retire_generation() {
        let mut pane = browser();
        let first = Arc::downgrade(&pane.generation);
        pane = browser();
        assert!(first.upgrade().is_none());
        let next = Arc::downgrade(&pane.generation);
        drop(pane);
        assert!(next.upgrade().is_none());
    }
}
