//! Whether the default microphone is muted in Windows.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCapture, eConsole, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

#[derive(Debug, Clone, Copy)]
pub struct Level {
    pub muted: bool,
    /// From 0.0 to 1.0.
    pub volume: f32,
}

pub fn default_level() -> Option<Level> {
    // SAFETY: COM is balanced on this thread, and the interfaces are released
    // before it is closed.
    unsafe {
        let initialised = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let level = read();
        if initialised {
            CoUninitialize();
        }
        level.ok()
    }
}

unsafe fn read() -> windows::core::Result<Level> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let microphone = devices.GetDefaultAudioEndpoint(eCapture, eConsole)?;
    let volume: IAudioEndpointVolume = microphone.Activate(CLSCTX_ALL, None)?;
    Ok(Level {
        muted: volume.GetMute()?.as_bool(),
        volume: volume.GetMasterVolumeLevelScalar()?,
    })
}
