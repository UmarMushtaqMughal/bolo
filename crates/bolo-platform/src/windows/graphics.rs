//! Bolo's place on the graphics card.
//!
//! When another program keeps a card busy, Windows shares it out and a dictation
//! takes several times longer. Any program may ask for its work to go first.

use std::ffi::c_void;

use windows::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics,
    D3DKMTSetProcessSchedulingPriorityClass, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERREGISTRYINFO,
    D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, D3DKMT_QUERYSTATISTICS,
    D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_PROCESS_SEGMENT,
    D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT, D3DKMT_QUERYSTATISTICS_RESULT, D3DKMT_QUERYSTATISTICS_SEGMENT,
    D3DKMT_QUERYSTATISTICS_TYPE, D3DKMT_SCHEDULINGPRIORITYCLASS_NORMAL,
    D3DKMT_SCHEDULINGPRIORITYCLASS_REALTIME, KMTQAITYPE_ADAPTERREGISTRYINFO,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_INFORMATION};

pub fn go_first(process_id: u32, first: bool) {
    let class = if first {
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
pub fn draws_a_screen(card: &str) -> bool {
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
        .any(|device| is_same_card(&text(&device.DeviceString), card))
}

/// Bytes in use on a card by all programs together.
pub fn memory_in_use(card: &str) -> Option<u64> {
    // SAFETY: the query is made for no process in particular.
    on_card(card, |adapter| unsafe {
        segment_bytes(adapter, HANDLE::default(), false)
    })
}

/// Bytes a process wants on the card but has in normal memory instead. A small
/// amount is always there, for exchanging data with the card.
pub fn memory_moved_off(card: &str, process_id: u32) -> Option<u64> {
    // SAFETY: the handle is closed again after the query.
    on_card(card, |adapter| unsafe {
        let process = OpenProcess(PROCESS_QUERY_INFORMATION, false, process_id).ok()?;
        let bytes = segment_bytes(adapter, process, true);
        let _ = CloseHandle(process);
        bytes
    })
}

/// Ask something about the card with this name.
fn on_card<T>(card: &str, ask: impl FnOnce(LUID) -> Option<T>) -> Option<T> {
    let mut adapters = [D3DKMT_ADAPTERINFO::default(); 16];
    let mut list = D3DKMT_ENUMADAPTERS2 {
        NumAdapters: adapters.len() as u32,
        pAdapters: adapters.as_mut_ptr(),
    };
    // SAFETY: `list` describes `adapters`, and every handle is closed again.
    unsafe {
        D3DKMTEnumAdapters2(&mut list).ok().ok()?;
        let adapters = &adapters[..adapters.len().min(list.NumAdapters as usize)];
        let answer = adapters
            .iter()
            .find(|adapter| is_same_card(&adapter_name(adapter.hAdapter), card))
            .and_then(|adapter| ask(adapter.AdapterLuid));
        for adapter in adapters {
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                hAdapter: adapter.hAdapter,
            });
        }
        answer
    }
}

unsafe fn adapter_name(adapter: u32) -> String {
    let mut names = D3DKMT_ADAPTERREGISTRYINFO::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: KMTQAITYPE_ADAPTERREGISTRYINFO,
        pPrivateDriverData: (&raw mut names).cast::<c_void>(),
        PrivateDriverDataSize: std::mem::size_of_val(&names) as u32,
    };
    let _ = D3DKMTQueryAdapterInfo(&mut query);
    text(&names.AdapterString)
}

/// Bytes used in the card's own memory, or in the parts of normal memory it can
/// reach, which Windows calls apertures. For one process, or for all together.
unsafe fn segment_bytes(adapter: LUID, process: HANDLE, in_apertures: bool) -> Option<u64> {
    let ask = |kind: D3DKMT_QUERYSTATISTICS_TYPE, segment: u32| -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
        let mut statistics = D3DKMT_QUERYSTATISTICS {
            Type: kind,
            AdapterLuid: adapter,
            hProcess: process,
            ..Default::default()
        };
        // At the same place for all the queries used here.
        statistics.Anonymous.QuerySegment = D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: segment };
        D3DKMTQueryStatistics(&raw mut statistics).ok().ok()?;
        Some(statistics.QueryResult)
    };
    let segments = ask(D3DKMT_QUERYSTATISTICS_ADAPTER, 0)?
        .AdapterInformation
        .NbSegments;
    let bytes = (0..segments)
        .filter_map(|index| {
            let segment = ask(D3DKMT_QUERYSTATISTICS_SEGMENT, index)?.SegmentInformation;
            if (segment.Aperture != 0) != in_apertures {
                return None;
            }
            if process.is_invalid() {
                return Some(segment.BytesResident);
            }
            let of_process = ask(D3DKMT_QUERYSTATISTICS_PROCESS_SEGMENT, index)?;
            Some(of_process.ProcessSegmentInformation.BytesCommitted)
        })
        .sum();
    Some(bytes)
}

fn text(buffer: &[u16]) -> String {
    let length = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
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
        assert_eq!(memory_in_use("A card nobody has"), None);
    }
}
