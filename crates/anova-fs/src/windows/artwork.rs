use super::*;
use windows::Win32::{Foundation::SIZE, Graphics::Gdi::*};

pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}
struct Owned(HBITMAP);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: GetImage transferred ownership and the bitmap is never selected.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
pub fn extract(path: &Path, edge: i32, thumbnail: bool) -> io::Result<Bitmap> {
    let name = wide(path);
    let edge = edge.clamp(16, 256);
    // SAFETY: dedicated worker balances COM after dropping the item and bitmap.
    // The path is terminated. GetObjectW receives exactly one BITMAP.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apt = Apartment;
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
        let bitmap = Owned(factory.GetImage(
            SIZE { cx: edge, cy: edge },
            if thumbnail {
                SIIGBF_THUMBNAILONLY
            } else {
                SIIGBF_ICONONLY
            },
        )?);
        let mut shape = BITMAP::default();
        if GetObjectW(
            bitmap.0.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut shape).cast()),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let (w, h) = (shape.bmWidth, shape.bmHeight);
        if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: top-down 32-bit rows have no padding, buffer holds h rows.
        let rows = GetDIBits(
            dc,
            bitmap.0,
            0,
            h as u32,
            Some(bgra.as_mut_ptr().cast()),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if rows != h {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            for p in bgra.as_chunks_mut::<4>().0 {
                p[3] = 255
            }
        }
        Ok(Bitmap {
            width: w as u32,
            height: h as u32,
            bgra,
        })
    }
}
#[test]
fn native_icons() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let text = dir.path().join("example.txt");
    std::fs::write(&text, [])?;
    for p in [dir.path(), &text, &std::env::current_exe()?] {
        let b = extract(p, 32, false)?;
        assert_eq!(b.bgra.len(), (b.width * b.height * 4) as usize);
    }
    Ok(())
}
