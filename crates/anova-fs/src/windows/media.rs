use super::document::input_stream;
use anova_core::preview::{Content, Error};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Media::{Core::MediaSource, Playback::MediaPlayer},
    Storage::Streams::InMemoryRandomAccessStream,
    Win32::Media::MediaFoundation::*,
};
mod libraries;

type Result<T> = std::result::Result<T, Error>;
fn native(_: windows_core::Error) -> Error {
    Error::Unsupported
}

pub fn play(
    data: &[u8],
    video: bool,
    flag: &AtomicBool,
    mut publish: impl FnMut(Content),
) -> Result<()> {
    let (_apartment, input) = input_stream(data)?;
    if flag.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    if video {
        return frames(&input, flag, publish);
    }
    let source = MediaSource::CreateFromStream(&input, &windows_core::HSTRING::from("audio/wav"))
        .map_err(native)?;
    let player = MediaPlayer::new().map_err(native)?;
    let result = (|| {
        player.SetVolume(0.3).map_err(native)?;
        player.SetSource(&source).map_err(native)?;
        player.Play().map_err(native)?;
        let session = player.PlaybackSession().map_err(native)?;
        let start = Instant::now();
        let mut last = 0;
        while start.elapsed() < Duration::from_secs(5) && !flag.load(Ordering::Relaxed) {
            let ms = (session.Position().map_err(native)?.Duration.max(0) / 10000) as u64;
            if ms > last {
                last = ms;
                publish(Content::Media {
                    video: false,
                    playing: true,
                    elapsed_ms: ms,
                })
            }
            if last > 0
                && session.PlaybackState().map_err(native)?
                    == windows::Media::Playback::MediaPlaybackState::Paused
            {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if last == 0 {
            return Err(Error::Unavailable);
        }
        Ok(())
    })();
    let _ = player.Close();
    let _ = source.Close();
    result
}
struct Foundation;
impl Drop for Foundation {
    fn drop(&mut self) {
        // SAFETY: The reader and all its buffers are released before this guard.
        unsafe {
            let _ = MFShutdown();
        }
    }
}
fn frames(
    input: &InMemoryRandomAccessStream,
    flag: &AtomicBool,
    mut publish: impl FnMut(Content),
) -> Result<()> {
    let _libraries = libraries::load()?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: Called on the initialized MTA worker. All COM objects stay local.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(native)?;
    let _mf = Foundation;
    // SAFETY: All pointers reference live output slots or SDK constants. The source
    // is a bounded memory stream. Only request RGB32 after checking the native size.
    let (reader, width, height) = unsafe {
        let bytes = MFCreateMFByteStreamOnStreamEx(input).map_err(native)?;
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1).map_err(native)?;
        let attrs = attrs.ok_or(Error::Unavailable)?;
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(native)?;
        let reader = MFCreateSourceReaderFromByteStream(&bytes, &attrs).map_err(native)?;
        let info = reader.GetNativeMediaType(stream, 0).map_err(native)?;
        if info.GetGUID(&MF_MT_SUBTYPE).map_err(native)? != MFVideoFormat_H264 {
            return Err(Error::Unsupported);
        }
        let size = info.GetUINT64(&MF_MT_FRAME_SIZE).map_err(native)?;
        let (w, h) = ((size >> 32) as u32, size as u32);
        if w == 0 || h == 0 || w > 1280 || h > 720 {
            return Err(Error::TooLarge);
        }
        let rgb = MFCreateMediaType().map_err(native)?;
        rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(native)?;
        rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(native)?;
        reader
            .SetCurrentMediaType(stream, None, &rgb)
            .map_err(native)?;
        (reader, w, h)
    };
    let start = Instant::now();
    let mut first = None;
    let mut next = 0;
    let mut shown = false;
    let mut layout = (width, height);
    for _ in 0..300 {
        if flag.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if start.elapsed() >= Duration::from_secs(5) {
            break;
        }
        let (mut flags, mut time, mut sample) = (0, 0, None);
        // SAFETY: These three writable slots remain valid for this synchronous call.
        unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut time),
                Some(&mut sample),
            )
        }
        .map_err(native)?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            // SAFETY: Revalidate the active output format on the same worker.
            unsafe {
                let current = reader.GetCurrentMediaType(stream).map_err(native)?;
                let d = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(native)?;
                // H.264 decoders can pad to a complete macroblock.
                let (coded_w, coded_h) = ((d >> 32) as u32, d as u32);
                let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_err(native)?;
                if current.GetGUID(&MF_MT_SUBTYPE).map_err(native)? != MFVideoFormat_RGB32
                    || !(width..=width.next_multiple_of(16)).contains(&coded_w)
                    || !(height..=height.next_multiple_of(16)).contains(&coded_h)
                    || stride != coded_w * 4
                {
                    return Err(Error::Unsupported);
                }
                layout = (coded_w, coded_h);
            }
            flags &= !(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32);
        }
        if flags != 0 {
            return Err(Error::Unsupported);
        }
        let Some(sample) = sample else { continue };
        let delta = time.saturating_sub(*first.get_or_insert(time)) / 10000;
        if delta >= 5000 {
            break;
        }
        if delta < next {
            continue;
        }
        while start.elapsed().as_millis() < (delta as u128) {
            if flag.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            thread::sleep(Duration::from_millis(5))
        }
        next = delta + 80;
        let expected = (layout.0 * layout.1 * 4) as usize;
        // SAFETY: The sample owns the buffer. Lock reports its valid byte count,
        // checked before copying. No pointer or slice survives Unlock.
        let mut bgra = unsafe {
            let buffer = sample.ConvertToContiguousBuffer().map_err(native)?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0;
            buffer
                .Lock(&mut ptr, None, Some(&mut len))
                .map_err(native)?;
            let pixels = if len as usize == expected && !ptr.is_null() {
                let bytes = std::slice::from_raw_parts(ptr, expected);
                let mut packed = Vec::with_capacity((width * height * 4) as usize);
                for row in bytes
                    .chunks_exact(layout.0 as usize * 4)
                    .take(height as usize)
                {
                    packed.extend_from_slice(&row[..width as usize * 4])
                }
                Some(packed)
            } else {
                None
            };
            buffer.Unlock().map_err(native)?;
            pixels.ok_or(Error::Unsupported)?
        };
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel[3] = 255
        }
        publish(Content::Image {
            width,
            height,
            bgra,
        });
        shown = true;
    }
    if !shown {
        return Err(Error::Corrupt);
    }
    Ok(())
}

#[test]
#[ignore = "requires local video fixture"]
fn test_movie() {
    let input = std::fs::read(std::env::var_os("M6_VIDEO_FIXTURE").unwrap()).unwrap();
    let mut count = 0;
    play(&input, true, &AtomicBool::new(false), |_| count += 1).unwrap();
    assert!(count > 1);
}
