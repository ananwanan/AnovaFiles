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
struct Job(Request, Flag, bool);
pub struct Lane {
    tx: Sender<Job>,
    current: Option<Flag>,
}
impl Lane {
    pub fn spawn(limits: Limits) -> io::Result<(Self, Receiver<Reply>)> {
        let limits = Limits {
            cache: limits.cache.min(128 << 20),
            ..limits
        };
        let (tx, rx) = bounded::<Job>(1);
        let (out, replies) = bounded(1);
        std::thread::Builder::new()
            .name("anova-preview".into())
            .spawn(move || {
                let mut cache = Cache::default();
                while let Ok(Job(req, flag, play)) = rx.recv_blocking() {
                    for _ in 0..10 {
                        if flag.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let result = load_request(&req, &flag, limits, &mut cache, play, &out);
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
        self.schedule(r, false)
    }
    pub fn schedule(&mut self, r: Request, play: bool) -> Result<(), Error> {
        self.cancel();
        let flag = Flag::default();
        self.current = Some(flag.clone());
        self.tx
            .force_send(Job(r, flag, play))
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
                Content::Media { .. } => return,
            };
        // Skip large frames to avoid duplicating a nearly cache-sized texture.
        if charge > budget || matches!(p.content, Content::Image { .. }) && charge > 32 << 20 {
            return;
        }
        while self.used + charge > budget || self.entries.len() >= 256 {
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
#[cfg(test)]
fn load(req: &Request, flag: &AtomicBool, l: Limits, cache: &mut Cache) -> Output {
    load_request(req, flag, l, cache, false, &bounded(1).0)
}
fn load_request(
    req: &Request,
    flag: &AtomicBool,
    l: Limits,
    cache: &mut Cache,
    play: bool,
    out: &Sender<Reply>,
) -> Output {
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
        if data.len() >= 12 && Provider::detect(&data) != Provider::Text {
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
        let mut pages = None;
        let content = match Provider::detect(&data) {
            #[cfg(windows)]
            Provider::Media(video) => {
                if play {
                    verify_unchanged(path, &before)?;
                    crate::windows::media::play(&data, video, flag, |content| {
                        let _ = out.force_send((
                            req.clone(),
                            Ok(Preview {
                                content,
                                pages: None,
                                bytes,
                            }),
                        ));
                    })?;
                }
                Content::Media {
                    video,
                    playing: false,
                    elapsed_ms: 0,
                }
            }
            #[cfg(not(windows))]
            Provider::Media(_) => return Err(Error::Unsupported),
            Provider::Text => decode_text(&data, bytes > data.len() as u64, flag)?,
            Provider::Image => decode_image(&data, flag)?,
            #[cfg(windows)]
            Provider::Pdf => {
                let (png, count) = crate::windows::document::page(&data, req.page, flag)?;
                pages = Some(count);
                decode_image(&png, flag)?
            }
            #[cfg(not(windows))]
            Provider::Pdf => return Err(Error::Unsupported),
        };
        check(flag)?;
        let p = Preview {
            bytes,
            content,
            pages,
        };
        if pages.is_none() {
            cache.insert(data, &p, l.cache);
        }
        p
    };
    check(flag)?;
    verify_unchanged(path, &before)?;
    Ok(p)
}
fn verify_unchanged(path: &std::path::Path, before: &fs::Metadata) -> Result<(), Error> {
    let bytes = before.len();
    let after = fs::symlink_metadata(path)?;
    regular(&after)?;
    if after.len() != bytes
        || after.modified()? != before.modified()?
        || after.created().ok() != before.created().ok()
    {
        return Err(Error::Changed);
    }
    Ok(())
}

/// Decode one bounded archive member in memory on a worker. Never cache
/// decrypted data, create a launchable file or hand a member path to the OS.
pub fn decode_member(data: &[u8], flag: &AtomicBool) -> Result<Preview, Error> {
    check(flag)?;
    if data.len() > 2 << 20 {
        return Err(Error::TooLarge);
    }
    let content = match Provider::detect(data) {
        Provider::Text => decode_text(data, false, flag)?,
        Provider::Image => decode_image(data, flag)?,
        Provider::Media(_) | Provider::Pdf => return Err(Error::Unsupported),
    };
    check(flag)?;
    Ok(Preview {
        bytes: data.len() as u64,
        content,
        pages: None,
    })
}

#[test]
fn archive_member_decoder_is_bounded_and_never_plays_media() {
    let flag = AtomicBool::new(false);
    let preview = decode_member("雪\n".as_bytes(), &flag).unwrap();
    assert!(matches!(preview.content, Content::Text { body, .. } if &*body == "雪\n"));
    assert_eq!(
        decode_member(&vec![0; (2 << 20) + 1], &flag).unwrap_err(),
        Error::TooLarge
    );
    assert_eq!(
        decode_member(b"RIFF0000WAVE", &flag).unwrap_err(),
        Error::Unsupported
    );
    flag.store(true, Ordering::Relaxed);
    assert_eq!(decode_member(b"abc", &flag).unwrap_err(), Error::Cancelled);
}

fn decode_text(data: &[u8], truncated: bool, flag: &AtomicBool) -> Result<Content, Error> {
    let (body, encoding) = if data.starts_with(&[255, 254]) || data.starts_with(&[254, 255]) {
        let le = data[0] == 255;
        let (words, tail) = data[2..].as_chunks::<2>();
        let mut text: String = char::decode_utf16(words.iter().map(|b| {
            if le {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        }))
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
        if !tail.is_empty() {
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

fn validate(w: u32, h: u32) -> Result<(), Error> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || u64::from(w) * u64::from(h) > 32_000_000 {
        return Err(Error::TooLarge);
    }
    Ok(())
}
fn decode_image(data: &[u8], flag: &AtomicBool) -> Result<Content, Error> {
    use image::{DynamicImage, ImageDecoder, ImageFormat::*, ImageReader};
    let format = match image::guess_format(data) {
        Ok(f @ (Png | Jpeg | Bmp | WebP)) => f,
        _ => return Err(Error::Corrupt),
    };
    let mut reader = ImageReader::with_format(io::Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let convert = |e| match e {
        image::ImageError::Limits(_) => Error::TooLarge,
        _ => Error::Corrupt,
    };
    let mut decoder = reader.into_decoder().map_err(convert)?;
    let (w, h) = decoder.dimensions();
    validate(w, h)?;
    if decoder.total_bytes() > 256 << 20 {
        return Err(Error::TooLarge);
    }
    let orientation = decoder.orientation().map_err(convert)?;
    check(flag)?;
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(convert)?;
    check(flag)?;
    decoded.apply_orientation(orientation);
    let pixels = decoded.into_rgba8();
    let (width, height) = pixels.dimensions();
    let mut bgra = pixels.into_raw();
    for chunk in bgra.chunks_mut(65536) {
        check(flag)?;
        for pixel in chunk.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2)
        }
    }
    Ok(Content::Image {
        width,
        height,
        bgra,
    })
}
#[test]
fn image_limits() {
    assert!(validate(8000, 4000).is_ok());
    assert!(validate(8000, 4001).is_err());
    assert!(validate(u32::MAX, u32::MAX).is_err());
    let flag = AtomicBool::new(false);
    assert!(decode_image(b"BM", &flag).is_err());
    for format in [
        image::ImageFormat::Png,
        image::ImageFormat::Jpeg,
        image::ImageFormat::WebP,
        image::ImageFormat::Bmp,
    ] {
        let mut data = io::Cursor::new(vec![]);
        let input = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            3,
            image::Rgba([1, 2, 3, 4]),
        ));
        input.write_to(&mut data, format).unwrap();
        let Content::Image {
            width,
            height,
            bgra,
        } = decode_image(data.get_ref(), &flag).unwrap()
        else {
            panic!()
        };
        assert_eq!((width, height), (2, 3));
        if format == image::ImageFormat::Png {
            assert_eq!(bgra[..4], [3, 2, 1, 4])
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn request() -> Request {
        Request {
            pane: anova_core::PaneId(1),
            generation: Default::default(),
            serial: 0,
            page: 0,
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
            pages: None,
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

#[cfg(test)]
mod regression {
    use super::*;
    use anova_core::PaneId;
    #[test]
    fn replacement_between_read_and_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test");
        fs::write(&file, b"first").unwrap();
        let before = fs::metadata(&file).unwrap();
        fs::write(&file, b"second").unwrap();
        assert_eq!(verify_unchanged(&file, &before), Err(Error::Changed));
        fs::remove_file(&file).unwrap();
        assert_eq!(
            verify_unchanged(&file, &before),
            Err(Error::Io(io::ErrorKind::NotFound))
        );
    }
    #[test]
    fn orientation() {
        let mut jpeg = io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 3)
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        // APP1 with a little-endian TIFF orientation of 6 (90 degrees clockwise).
        let exif=b"\xff\xe1\x00\x22Exif\x00\x00II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
        jpeg.get_mut().splice(2..2, exif.iter().copied());
        assert!(matches!(
            decode_image(jpeg.get_ref(), &AtomicBool::new(false)),
            Ok(Content::Image {
                width: 3,
                height: 2,
                ..
            })
        ));
    }
    #[test]
    #[cfg(windows)]
    fn denied_file() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let r = Request {
            path: dir.path().join("private"),
            ..tests::request()
        };
        fs::write(&r.path, b"secret").unwrap();
        let user = Command::new("whoami")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&user.stdout);
        let sid = text.trim().rsplit('"').nth(1).unwrap();
        assert!(sid.starts_with("S-1-"));
        let acl = |action: &str, rule: String| {
            Command::new("icacls")
                .arg(&r.path)
                .args([action, &rule])
                .output()
                .unwrap()
                .status
                .success()
        };
        assert!(acl("/deny", format!("*{sid}:(RD)")));
        let result = load(
            &r,
            &AtomicBool::new(false),
            Limits::default(),
            &mut Cache::default(),
        );
        assert!(acl("/remove:d", format!("*{sid}")));
        assert!(matches!(
            result,
            Err(Error::Io(io::ErrorKind::PermissionDenied))
        ));
    }
    #[test]
    fn stale_identity() {
        let r = tests::request();
        let mut newer = r.clone();
        newer.generation.advance();
        for stale in [
            newer,
            Request {
                pane: PaneId(2),
                ..r.clone()
            },
            Request {
                serial: 1,
                ..r.clone()
            },
            Request {
                path: "other".into(),
                ..r.clone()
            },
        ] {
            assert_ne!(Some(&r), Some(&stale))
        }
    }
    #[test]
    fn permission_and_cancel() {
        assert_eq!(
            Error::from(io::Error::from(io::ErrorKind::PermissionDenied)),
            Error::Io(io::ErrorKind::PermissionDenied)
        );
        assert!(matches!(
            load(
                &tests::request(),
                &AtomicBool::new(true),
                Limits::default(),
                &mut Cache::default()
            ),
            Err(Error::Cancelled)
        ));
    }
    #[test]
    #[cfg(windows)]
    fn long_locked_path() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("资料".repeat(64)).join("测试".repeat(64));
        fs::create_dir_all(&dir).unwrap();
        let r = Request {
            path: dir.join("文.txt"),
            ..tests::request()
        };
        fs::write(&r.path, b"preview").unwrap();
        let read = || {
            load(
                &r,
                &AtomicBool::new(false),
                Limits::default(),
                &mut Cache::default(),
            )
        };
        assert!(read().is_ok());
        let _lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&r.path)
            .unwrap();
        assert!(matches!(read(), Err(Error::Io(_))));
    }
    #[test]
    #[cfg(windows)]
    #[ignore = "requires Windows developer mode or symlink privileges"]
    fn link() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file");
        fs::write(&file, b"private").unwrap();
        let r = Request {
            path: root.path().join("link"),
            ..tests::request()
        };
        std::os::windows::fs::symlink_file(file, &r.path).unwrap();
        assert!(matches!(
            load(
                &r,
                &AtomicBool::new(false),
                Limits::default(),
                &mut Cache::default()
            ),
            Err(Error::Unsupported)
        ));
    }
}
