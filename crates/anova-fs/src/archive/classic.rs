//! Shared strict M8 validation for preview, testing, extraction and creation.
use super::*;
use std::io::BufRead;
const MEMBER: u64 = 64 << 20;
const JOB: u64 = 256 << 20;
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}
pub(crate) fn catalog(
    mut cancelled: impl FnMut() -> bool,
    file: &mut File,
) -> io::Result<Vec<Member>> {
    let rows = probe_zip(&mut *file, &mut cancelled)
        .map_err(|e| invalid(&format!("ZIP directory: {e:?}")))?;
    if rows.is_empty() || rows.len() > 256 {
        return Err(invalid("Expected 1-256 ZIP files"));
    }

    let mut total = 0;
    let mut offset = 0;
    for m in &rows {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let name = std::str::from_utf8(&m.raw_name).map_err(|_| invalid("Expected UTF-8"))?;
        let directory = name.ends_with('/');
        if (!m.utf8 && !name.is_ascii())
            || m.extra
            || m.flags & !0x800 != 0
            || !matches!(m.method, 0 | 8)
            || (directory && (!matches!(m.attributes >> 28, 0 | 4) || m.expanded != 0))
            || (!directory && (!matches!(m.attributes >> 28, 0 | 8) || m.attributes & 0x10 != 0))
            || m.attributes & 0x448 != 0
        {
            return Err(invalid("Duplicate, special or unsupported ZIP member"));
        }
        total += u64::from(m.expanded);
        if total > JOB
            || u64::from(m.expanded) > MEMBER
            || u64::from(m.compressed) > MEMBER
            || m.expanded > m.compressed.saturating_mul(100)
            || (m.method == 0 && m.expanded != m.compressed)
        {
            return Err(invalid("ZIP size or ratio limit"));
        }
        if offset != u64::from(m.local) {
            return Err(invalid("Non-contiguous ZIP"));
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut h = [0; 30];
        file.read_exact(&mut h)?;
        let mut raw = vec![0; name.len()];
        file.read_exact(&mut raw)?;
        if &h[..4] != b"PK\x03\x04"
            || h[6..8] != m.flags.to_le_bytes()
            || h[8..10] != m.method.to_le_bytes()
            || h[14..18] != m.crc.to_le_bytes()
            || h[18..22] != m.compressed.to_le_bytes()
            || h[22..26] != m.expanded.to_le_bytes()
            || h[26..30] != (name.len() as u32).to_le_bytes()
            || raw != name.as_bytes()
        {
            return Err(invalid("Local ZIP header mismatch"));
        }
        offset += 30 + name.len() as u64 + u64::from(m.compressed);
        if offset > u64::from(m.directory_offset) {
            return Err(invalid("Overlapping ZIP data"));
        }
    }
    if offset != u64::from(rows[0].directory_offset) {
        return Err(invalid("Unsupported ZIP gap"));
    }
    Ok(rows)
}
pub(crate) fn decode(
    file: &mut File,
    m: &Member,
    mut check: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    file.seek(SeekFrom::Start(
        u64::from(m.local) + 30 + m.raw_name.len() as u64,
    ))?;
    let data = file.take(u64::from(m.compressed));
    let size = u64::from(m.expanded);
    let crc = if m.method == 0 {
        {
            let mut input = data;
            let mut buf = [0; 65536];
            let mut hash = crc32fast::Hasher::new();
            loop {
                check(&[])?;
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
                check(&buf[..n])?;
            }
            if input.limit() != 0 {
                return Err(invalid("Truncated ZIP data"));
            }
            hash.finalize()
        }
    } else {
        use flate2::{Decompress, FlushDecompress, Status};
        let mut decoder = Decompress::new(false);
        let mut data = io::BufReader::new(data);
        let mut hash = crc32fast::Hasher::new();
        let mut buf = [0; 65536];
        loop {
            check(&[])?;
            let (before, produced) = (decoder.total_in(), decoder.total_out());
            let status = decoder
                .decompress(data.fill_buf()?, &mut buf, FlushDecompress::None)
                .map_err(io::Error::other)?;
            let consumed = (decoder.total_in() - before) as usize;
            data.consume(consumed);
            let n = (decoder.total_out() - produced) as usize;
            if decoder.total_out() > size {
                return Err(invalid("Deflate exceeds expanded size"));
            }
            hash.update(&buf[..n]);
            check(&buf[..n])?;
            if status == Status::StreamEnd {
                break;
            }
            if consumed + n == 0 {
                return Err(invalid("Incomplete Deflate stream"));
            }
        }
        if decoder.total_in() != u64::from(m.compressed) || decoder.total_out() != size {
            return Err(invalid("Deflate length mismatch"));
        }
        hash.finalize()
    };
    if crc != m.crc {
        return Err(invalid("ZIP CRC mismatch"));
    }
    Ok(())
}
