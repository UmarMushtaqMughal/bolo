//! Priority on the graphics card.
//!
//! When another program keeps a card busy, Windows shares it out and a dictation
//! takes several times longer. Any program may ask for its work to go first.

use windows::Wdk::Graphics::Direct3D::{
    D3DKMTSetProcessSchedulingPriorityClass, D3DKMT_SCHEDULINGPRIORITYCLASS_NORMAL,
    D3DKMT_SCHEDULINGPRIORITYCLASS_REALTIME,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SET_INFORMATION};

pub fn go_first(process_id: u32, card: &str, first: bool) {
    // Where the desktop is drawn, everything on the screen would stutter.
    let class = if first && !draws_a_screen(card) {
        // The class below this one, "high", makes no measurable difference.
        D3DKMT_SCHEDULINGPRIORITYCLASS_REALTIME
    } else {
        D3DKMT_SCHEDULINGPRIORITYCLASS_NORMAL
    };
    // SAFETY: the handle is closed again.
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SET_INFORMATION, false, process_id) {
            // This fails for a process that does not use a card, and that is fine.
            let _ = D3DKMTSetProcessSchedulingPriorityClass(process, class);
            let _ = CloseHandle(process);
        }
    }
}

/// Laptops often have a card that only computes, while the processor's own
/// graphics draws every screen.
fn draws_a_screen(card: &str) -> bool {
    (0..)
        .map_while(|index| {
            let mut device = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            // SAFETY: `device` has the size it says it has.
            unsafe { EnumDisplayDevicesW(None, index, &mut device, 0) }
                .as_bool()
                .then_some(device)
        })
        .filter(|device| device.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP))
        .any(|device| {
            let name = String::from_utf16_lossy(&device.DeviceString);
            is_same_card(name.trim_end_matches('\0'), card)
        })
}

/// Drivers do not agree on whether the maker is part of the name.
fn is_same_card(one: &str, other: &str) -> bool {
    let (one, other) = (one.to_lowercase(), other.to_lowercase());
    !one.is_empty() && !other.is_empty() && (one.contains(&other) || other.contains(&one))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_recognised_by_name() {
        assert!(is_same_card("NVIDIA GeForce RTX 3060", "NVIDIA GeForce RTX 3060"));
        assert!(is_same_card("Radeon RX 6600", "AMD Radeon RX 6600"));
        assert!(!is_same_card("Intel(R) UHD Graphics", "NVIDIA T1200 Laptop GPU"));
        assert!(!is_same_card("", "NVIDIA T1200 Laptop GPU"));
        assert!(!draws_a_screen("A card nobody has"));
    }
}
