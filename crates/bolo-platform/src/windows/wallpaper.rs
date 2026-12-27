//! A small copy of the desktop wallpaper, for the glass look of the window.

use std::path::PathBuf;

use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Windows keeps the picture it is showing here, also for slideshows.
fn current_copy() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(folder.join(r"Microsoft\Windows\Themes\TranscodedWallpaper"))
}

fn chosen_file() -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    // SAFETY: the buffer is as long as stated.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buffer.len() as u32,
            Some(buffer.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let length = buffer.iter().position(|unit| *unit == 0)?;
    // Empty when the desktop is a plain colour.
    (length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

/// The wallpaper squeezed to `width` by `height`, row by row from the top.
pub fn pixels(width: u32, height: u32) -> Option<Vec<[u8; 3]>> {
    let chosen = chosen_file()?;
    let file = current_copy()
        .into_iter()
        .chain([chosen])
        .find(|file| file.is_file())?;
    // SAFETY: COM calls on objects that live until the end of the block; the
    // buffer has room for `height` rows of `stride` bytes.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let frame = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(file.as_path()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .and_then(|decoder| decoder.GetFrame(0))
            .ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, width, height, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat24bppRGB,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = width * 3;
        let mut bytes = vec![0u8; (stride * height) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut bytes).ok()?;
        Some(
            bytes
                .as_chunks::<3>()
                .0
                .iter()
                .map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect(),
        )
    }
}
