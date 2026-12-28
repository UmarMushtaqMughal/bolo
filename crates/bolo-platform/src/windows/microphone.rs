//! The input volume of a microphone, as in Windows' own sound settings.

use windows::core::{Error, Interface, Result, HSTRING};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, IMMDevice, IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use crate::InputVolume;

/// In front of Windows' own name in the ids of `bolo_audio::capture`.
const PREFIX: &str = "wasapi:";

/// Of a microphone by its id or by Windows' own name, or of the default one. One
/// that is unplugged must never cause a different device to be changed.
pub fn volume(microphone: Option<&str>) -> Option<InputVolume> {
    with_com(|| unsafe {
        // SAFETY: plain queries. Windows allocates the name, and it is freed here.
        let device = find(microphone)?;
        let name = device.GetId()?;
        let id = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let (mut least_db, mut most_db, mut step_db) = (0.0f32, 0.0f32, 0.0f32);
        volume.GetVolumeRange(&mut least_db, &mut most_db, &mut step_db)?;
        Ok(InputVolume {
            device: id,
            share: volume.GetMasterVolumeLevelScalar()?,
            decibels: volume.GetMasterVolumeLevel()?,
            most_decibels: most_db,
            is_muted: volume.GetMute()?.as_bool(),
        })
    })
}

/// `device` is Windows' own name, as in [`InputVolume`].
pub fn set_volume(device: &str, decibels: f32) -> bool {
    with_com(|| unsafe {
        // SAFETY: Windows checks the value.
        let volume: IAudioEndpointVolume = find(Some(device))?.Activate(CLSCTX_ALL, None)?;
        volume.SetMasterVolumeLevel(decibels, std::ptr::null())
    })
    .is_some()
}

unsafe fn find(microphone: Option<&str>) -> Result<IMMDevice> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = match microphone {
        Some(id) => devices.GetDevice(&HSTRING::from(id.strip_prefix(PREFIX).unwrap_or(id)))?,
        None => devices.GetDefaultAudioEndpoint(eCapture, eConsole)?,
    };
    if device.cast::<IMMEndpoint>()?.GetDataFlow()? != eCapture {
        return Err(Error::empty());
    }
    Ok(device)
}

fn with_com<T>(work: impl FnOnce() -> Result<T>) -> Option<T> {
    // SAFETY: COM is balanced on this thread, and `work` has released its
    // interfaces before it is closed.
    unsafe {
        let is_open = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = work();
        if is_open {
            CoUninitialize();
        }
        result.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leaves the volume as it is. A computer without a microphone passes too.
    #[test]
    fn the_volume_of_the_microphone_can_be_read_without_changing_it() {
        let Some(now) = volume(None) else {
            return;
        };
        assert!(!now.device.is_empty());
        assert!((0.0..=1.0).contains(&now.share), "{now:?}");
        assert!(now.decibels <= now.most_decibels + 0.1, "{now:?}");
        let same = volume(Some(&format!("{PREFIX}{}", now.device))).unwrap();
        assert_eq!(same.device, now.device);
        assert!(volume(Some("no such device")).is_none());
        assert!(!set_volume("no such device", 0.0));
    }
}
