//! Opt-in, in-process ETW markers for measuring the cadence of GPUI paints.
//! No file names, paths, user actions or identifiers are included in the payload.
use std::{
    io,
    mem::{offset_of, size_of},
    os::windows::ffi::OsStrExt,
    sync::atomic::{AtomicI64, Ordering},
};
use windows::{
    Win32::System::Diagnostics::Etw::*,
    core::{GUID, PCWSTR, w},
};

const PROVIDER: GUID = GUID::from_u128(0x72616a68_2a17_48c6_8390_9b570a8aaab7);
const SESSION: PCWSTR = w!("AnovaFiles.Paint");
static ACTIVE: AtomicI64 = AtomicI64::new(0);

#[repr(C)]
struct Properties {
    props: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
    file: [u16; 1024],
}

pub struct Trace {
    session: CONTROLTRACE_HANDLE,
    provider: REGHANDLE,
    properties: Box<Properties>,
}

/// Called outside the GPUI event loop. Only an explicit developer opt-in creates a trace.
pub fn start() -> Option<Trace> {
    if std::env::var_os("ANOVA_TRACE_PAINT").as_deref() != Some("1".as_ref()) {
        return None;
    }
    match Trace::open() {
        Ok(trace) => Some(trace),
        Err(e) => {
            eprintln!("Could not start paint trace: {e}");
            None
        }
    }
}

impl Trace {
    fn open() -> io::Result<Self> {
        let folder = tempfile::Builder::new().prefix("anova-paint-").tempdir()?;
        let path = folder.path().join("paint.etl");
        let file: Vec<_> = path.as_os_str().encode_wide().collect();
        let mut properties = Box::new(Properties {
            props: EVENT_TRACE_PROPERTIES {
                Wnode: WNODE_HEADER {
                    BufferSize: size_of::<Properties>() as u32,
                    ClientContext: 1,
                    Flags: WNODE_FLAG_TRACED_GUID,
                    Guid: PROVIDER,
                    ..Default::default()
                },
                BufferSize: 64,
                MinimumBuffers: 4,
                MaximumBuffers: 16,
                MaximumFileSize: 16,
                LogFileMode: EVENT_TRACE_PRIVATE_LOGGER_MODE
                    | EVENT_TRACE_PRIVATE_IN_PROC
                    | EVENT_TRACE_FILE_MODE_SEQUENTIAL,
                LoggerNameOffset: offset_of!(Properties, name) as u32,
                LogFileNameOffset: offset_of!(Properties, file) as u32,
                ..Default::default()
            },
            name: [0; 64],
            file: [0; 1024],
        });
        if file.len() >= properties.file.len() {
            return Err(io::Error::other("Trace path exceeds the ETW limit"));
        }
        properties.file[..file.len()].copy_from_slice(&file);
        let mut session = CONTROLTRACE_HANDLE::default();
        // SAFETY: Offset fields refer to writable, aligned storage in the same
        // allocation. Both strings are terminated. No provider callbacks escape.
        unsafe {
            StartTraceW(&mut session, SESSION, &mut properties.props).ok()?;
        }
        let mut trace = Self {
            session,
            provider: REGHANDLE::default(),
            properties,
        };
        // SAFETY: The live session is owned until Drop. The GUID is constant
        // and the handle out-parameter is valid for this synchronous call.
        unsafe {
            let error = EventRegister(&PROVIDER, None, None, &mut trace.provider);
            if error != 0 {
                return Err(io::Error::from_raw_os_error(error as i32));
            }
            EnableTraceEx2(
                session,
                &PROVIDER,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                4,
                0,
                0,
                1000,
                None,
            )
            .ok()?;
        }
        ACTIVE.store(trace.provider.0, Ordering::Release);
        let _ = folder.keep();
        eprintln!("ETW paint trace {}", path.display());
        Ok(trace)
    }
}

pub fn enabled() -> bool {
    ACTIVE.load(Ordering::Acquire) != 0
}

pub fn paint(populated: bool, loading: bool) {
    let provider = REGHANDLE(ACTIVE.load(Ordering::Acquire));
    if provider.0 != 0 {
        let state = match (populated, loading) {
            (false, _) => "Empty",
            (true, true) => "Enumerating",
            (true, false) => "Ready",
        };
        // Correlate the private session clock with the input driver's wall
        // clock. ETW timestamps themselves supply the frame intervals.
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let event = windows::core::HSTRING::from(format!("{state} {ns}"));
        // SAFETY: GPUI calls this synchronously before the main loop returns.
        // The provider lives across that loop and the UTF-16 payload spans the call.
        unsafe { EventWriteString(provider, 4, 1, &event) };
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        ACTIVE.store(0, Ordering::Release);
        // SAFETY: Called after the last paint, with the original session buffer
        // and handles held exclusively by this guard.
        unsafe {
            let stopped = ControlTraceW(
                self.session,
                PCWSTR::null(),
                &mut self.properties.props,
                EVENT_TRACE_CONTROL_STOP,
            );
            if self.provider.0 != 0 {
                EventUnregister(self.provider);
            }
            eprintln!(
                "ETW stop={} lost={} buffers_lost={}",
                stopped.0, self.properties.props.EventsLost, self.properties.props.LogBuffersLost
            );
        }
    }
}
