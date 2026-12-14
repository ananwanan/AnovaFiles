use anova_core::preview::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};
type Result<T> = std::result::Result<T, Error>;

pub(super) struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: This guard is scoped to the worker thread that initialized WinRT.
        unsafe { RoUninitialize() }
    }
}
pub(super) fn input_stream(data: &[u8]) -> Result<(Apartment, InMemoryRandomAccessStream)> {
    // SAFETY: The dedicated worker uses MTA and balances each successful initialization.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| Error::Unavailable)?;
    let _apartment = Apartment;
    let input = InMemoryRandomAccessStream::new().map_err(native)?;
    let writer = DataWriter::CreateDataWriter(&input).map_err(native)?;
    writer.WriteBytes(data).map_err(native)?;
    if writer.StoreAsync().map_err(native)?.get().map_err(native)? as usize != data.len() {
        return Err(Error::Corrupt);
    }
    writer.DetachStream().map_err(native)?;
    input.Seek(0).map_err(native)?;
    Ok((_apartment, input))
}
pub fn page(data: &[u8], index: u32, flag: &AtomicBool) -> Result<(Vec<u8>, u32)> {
    let (_apartment, input) = input_stream(data)?;
    let doc = PdfDocument::LoadFromStreamAsync(&input)
        .map_err(native)?
        .get()
        .map_err(native)?;
    let count = doc.PageCount().map_err(native)?;
    if index >= count {
        return Err(Error::Corrupt);
    }
    if flag.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let page = doc.GetPage(index).map_err(native)?;
    let size = page.Size().map_err(native)?;
    let (w, h) = (size.Width, size.Height);
    if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
        return Err(Error::Corrupt);
    }
    // WinRT can scale requested units by display density. Check the actual raster below.
    let scale = 800. / w.max(h);
    let opts = PdfPageRenderOptions::new().map_err(native)?;
    opts.SetDestinationWidth((w * scale).clamp(1., 800.) as u32)
        .map_err(native)?;
    opts.SetDestinationHeight((h * scale).clamp(1., 800.) as u32)
        .map_err(native)?;
    let out = InMemoryRandomAccessStream::new().map_err(native)?;
    page.RenderWithOptionsToStreamAsync(&out, &opts)
        .map_err(native)?
        .get()
        .map_err(native)?;
    page.Close().map_err(native)?;
    let n = out.Size().map_err(native)?;
    if n > 16 << 20 {
        return Err(Error::TooLarge);
    }
    if flag.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    out.Seek(0).map_err(native)?;
    let reader = DataReader::CreateDataReader(&out).map_err(native)?;
    if u64::from(
        reader
            .LoadAsync(n as u32)
            .map_err(native)?
            .get()
            .map_err(native)?,
    ) != n
    {
        return Err(Error::Corrupt);
    }
    let mut bytes = vec![0; n as usize];
    reader.ReadBytes(&mut bytes).map_err(native)?;
    let (width, height) =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png)
            .into_dimensions()
            .map_err(|_| Error::Corrupt)?;
    if width.max(height) > 1600 {
        return Err(Error::TooLarge);
    }
    Ok((bytes, count))
}
fn native(_: windows_core::Error) -> Error {
    Error::Corrupt
}
