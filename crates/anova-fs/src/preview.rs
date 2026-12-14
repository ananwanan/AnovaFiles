use anova_core::preview::*;
use async_channel::{Receiver, Sender, bounded};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
type Flag = Arc<AtomicBool>;
type Output = Result<Preview, Error>;
pub type Reply = (Request, Output);
struct Job(Request, Flag);
pub struct Lane {
    tx: Sender<Job>,
    current: Option<Flag>,
}
impl Lane {
    pub fn spawn(limits: Limits) -> io::Result<(Self, Receiver<Reply>)> {
        let (tx, rx) = bounded::<Job>(1);
        let (out, replies) = bounded(1);
        std::thread::Builder::new()
            .name("anova-preview".into())
            .spawn(move || {
                let mut cache = Cache::default();
                while let Ok(Job(req, flag)) = rx.recv_blocking() {
                    for _ in 0..10 {
                        if flag.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let result = load(&req, &flag, limits, &mut cache);
                    if !flag.load(Ordering::Relaxed) && out.force_send((req, result)).is_err() {
                        break;
                    }
                }
            })?;
        Ok((Self { tx, current: None }, replies))
    }
    pub fn cancel(&mut self) {
        if let Some(flag) = self.current.take() {
            flag.store(true, Ordering::Relaxed)
        }
    }
    pub fn submit(&mut self, r: Request) -> Result<(), Error> {
        self.cancel();
        let flag = Flag::default();
        self.current = Some(flag.clone());
        self.tx
            .force_send(Job(r, flag))
            .map_err(|_| Error::Unavailable)?;
        Ok(())
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.cancel()
    }
}
#[derive(Default)]
struct Cache {
    entries: VecDeque<(Vec<u8>, Preview, usize)>,
    used: usize,
}
impl Cache {
    fn insert(&mut self, data: Vec<u8>, p: &Preview, budget: usize) {
        let charge = data.capacity()
            + 256
            + match &p.content {
                Content::Text { body, lines, .. } => body.len() + std::mem::size_of_val(&**lines),
                Content::Image { bgra, .. } => bgra.len(),
            };
        if charge > budget {
            return;
        }
        while self.used + charge > budget {
            if let Some((_, _, n)) = self.entries.pop_front() {
                self.used -= n
            } else {
                break;
            }
        }
        self.used += charge;
        self.entries.push_back((data, p.clone(), charge))
    }
}
fn check(flag: &AtomicBool) -> Result<(), Error> {
    if flag.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
fn regular(m: &fs::Metadata) -> Result<(), Error> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(Error::Unsupported);
        }
    }
    if !m.is_file() {
        return Err(Error::Unsupported);
    }
    Ok(())
}
fn load(req: &Request, flag: &AtomicBool, l: Limits, cache: &mut Cache) -> Output {
    check(flag)?;
    let path = &req.path;
    regular(&fs::symlink_metadata(path)?)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut file = options.open(path)?;
    let before = file.metadata()?;
    regular(&before)?;
    let bytes = before.len();
    let mut data = Vec::new();
    let mut buf = [0; 32768];
    let mut limit = l.text.clamp(16, 2 << 20);
    while data.len() < limit {
        check(flag)?;
        let n = file.read(&mut buf[..(limit - data.len()).min(32768)])?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() >= 12 && Provider::detect(&data) == Provider::Image {
            limit = 32 << 20;
            if bytes > limit as u64 {
                return Err(Error::TooLarge);
            }
        }
    }
    if data.len() as u64 != bytes.min(limit as u64) {
        return Err(Error::Changed);
    }
    let hit = cache
        .entries
        .iter()
        .find(|(d, p, _)| p.bytes == bytes && d == &data);
    let p = if let Some((_, p, _)) = hit {
        p.clone()
    } else {
        let content = match Provider::detect(&data) {
            Provider::Text => decode_text(&data, bytes > data.len() as u64, flag)?,
            Provider::Image => decode_image(&data, flag)?,
        };
        check(flag)?;
        let p = Preview { bytes, content };
        cache.insert(data, &p, l.cache);
        p
    };
    check(flag)?;
    let after = fs::symlink_metadata(path)?;
    regular(&after)?;
    if after.len() != bytes
        || after.modified()? != before.modified()?
        || after.created().ok() != before.created().ok()
    {
        return Err(Error::Changed);
    }
    Ok(p)
}

fn decode_text(data: &[u8], truncated: bool, flag: &AtomicBool) -> Result<Content, Error> {
    let (body, encoding) = if data.starts_with(&[255, 254]) || data.starts_with(&[254, 255]) {
        let le = data[0] == 255;
        let mut words = data[2..].chunks_exact(2);
        let mut text: String = char::decode_utf16(words.by_ref().map(|b| {
            if le {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        }))
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
        if !words.remainder().is_empty() {
            text.push(char::REPLACEMENT_CHARACTER)
        }
        (text, if le { "UTF-16LE" } else { "UTF-16BE" })
    } else {
        let text = String::from_utf8_lossy(data.strip_prefix(&[239, 187, 191]).unwrap_or(data));
        let encoding = if matches!(text, std::borrow::Cow::Owned(_)) {
            "UTF-8 (replacement)"
        } else {
            "UTF-8"
        };
        (text.into_owned(), encoding)
    };
    check(flag)?;
    if body.contains('\0')
        || body
            .chars()
            .filter(|c| c.is_control() && !c.is_whitespace() || *c == char::REPLACEMENT_CHARACTER)
            .count()
            > body.len() / 10 + 1
    {
        return Err(Error::Binary);
    }
    let mut lines = vec![0];
    lines.extend(body.match_indices('\n').map(|(i, _)| i + 1));
    Ok(Content::Text {
        body: body.into(),
        lines: lines.into(),
        encoding,
        truncated,
    })
}
#[test]
fn encodings() {
    let flag = AtomicBool::new(false);
    for data in [&[255, 254, 65, 0], &[254, 255, 0, 65]] {
        assert!(matches!(decode_text(data,false,&flag),Ok(Content::Text{body,..}) if &*body=="A"));
    }
    assert!(matches!(
        decode_text(b"a\xff", false, &flag),
        Ok(Content::Text {
            encoding: "UTF-8 (replacement)",
            ..
        })
    ));
    assert!(matches!(
        decode_text(b"a\0", false, &flag),
        Err(Error::Binary)
    ));
}
#[test]
fn reload_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("试验.txt");
    let r = Request {
        path: path.clone(),
        ..tests::request()
    };
    let mut c = Cache::default();
    let flag = AtomicBool::new(false);
    let mut read = || {
        load(
            &r,
            &flag,
            Limits {
                text: 16,
                ..Default::default()
            },
            &mut c,
        )
    };
    for ch in ["a", "b"] {
        fs::write(&path, ch.repeat(64)).unwrap();
        assert!(
            matches!(read().unwrap().content,Content::Text{body,truncated:true,..} if body.starts_with(ch)&&body.len()==16)
        );
    }
    fs::remove_file(path).unwrap();
    assert!(matches!(read(), Err(Error::Io(io::ErrorKind::NotFound))));
}
fn decode_image(_: &[u8], _: &AtomicBool) -> Result<Content, Error> {
    Err(Error::Unsupported)
}
#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn request() -> Request {
        Request {
            pane: anova_core::PaneId(1),
            generation: Default::default(),
            serial: 0,
            path: "missing".into(),
        }
    }
    #[test]
    fn saturated_lane_keeps_only_last() {
        let (tx, rx) = bounded(1);
        let mut lane = Lane { tx, current: None };
        lane.submit(request()).unwrap();
        let first = lane.current.clone().unwrap();
        for serial in 1..1000 {
            lane.submit(Request {
                serial,
                ..request()
            })
            .unwrap()
        }
        assert_eq!(check(&first), Err(Error::Cancelled));
        let job = rx.try_recv().unwrap();
        assert_eq!(job.0.serial, 999);
        assert!(rx.is_empty());
        drop(lane);
        assert_eq!(check(&job.1), Err(Error::Cancelled));
    }
    #[test]
    fn eviction() {
        let mut c = Cache::default();
        let p = Preview {
            bytes: 4,
            content: Content::Image {
                width: 1,
                height: 1,
                bgra: vec![0; 4],
            },
        };
        for i in 0..10 {
            c.insert(vec![i; 4], &p, 300)
        }
        assert_eq!(c.entries.len(), 1);
        assert_eq!(c.entries[0].0[0], 9);
        assert!(c.used <= 300)
    }
}
