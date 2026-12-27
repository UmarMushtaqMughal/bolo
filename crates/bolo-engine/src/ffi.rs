//! Raw C ABI of `transcribe.dll` / `libtranscribe` (transcribe.cpp v0.6.x).
//!
//! The library is opened at runtime rather than linked, so building Bolo needs
//! neither a C++ toolchain nor the Vulkan SDK, and the CPU/Vulkan/CUDA builds
//! can be swapped by replacing a folder. Every struct below is checked against
//! the sizes the library reports for itself before any other call is made (see
//! [`Api::verify_layout`]), because transcribe.cpp does not promise a stable
//! ABI before 1.0.

use std::ffi::{c_char, c_int, c_void};
use std::path::Path;

use libloading::Library;

pub type Status = c_int;

pub const STATUS_OK: Status = 0;
pub const STATUS_OUT_OF_MEMORY: Status = 7;
pub const STATUS_BACKEND: Status = 8;
pub const STATUS_ABORTED: Status = 13;
pub const STATUS_OUTPUT_TRUNCATED: Status = 18;
pub const STATUS_OUTPUT_REPETITION: Status = 19;

pub const BACKEND_AUTO: c_int = 0;
pub const BACKEND_CPU: c_int = 1;
pub const BACKEND_METAL: c_int = 2;
pub const BACKEND_VULKAN: c_int = 3;
pub const BACKEND_CUDA: c_int = 5;

pub const TASK_TRANSCRIBE: c_int = 0;
pub const TASK_TRANSLATE: c_int = 1;

pub const TIMESTAMPS_NONE: c_int = 0;
pub const TIMESTAMPS_AUTO: c_int = 1;

pub const DEVICE_TYPE_GPU: c_int = 1;
pub const DEVICE_TYPE_IGPU: c_int = 2;

pub const EXT_SLOT_RUN: c_int = 0;
/// `'WHRN'`, the Whisper run extension.
pub const EXT_KIND_WHISPER_RUN: u32 = 0x4E52_4857;

macro_rules! opaque {
    ($($name:ident),* $(,)?) => {
        $(
            #[repr(C)]
            pub struct $name {
                _private: [u8; 0],
            }
        )*
    };
}

opaque!(RawModel, RawSession, RawVadSession, RawDiarizeSession, RawDevice);

#[repr(C)]
pub struct Ext {
    pub size: u64,
    pub kind: u32,
}

#[repr(C)]
pub struct RawDeviceInfo {
    pub struct_size: u64,
    pub name: *const c_char,
    pub description: *const c_char,
    pub kind: *const c_char,
    pub device_id: *const c_char,
    pub memory_total: u64,
    pub memory_free: u64,
    pub device_type: c_int,
    pub device_uuid: *const c_char,
}

#[repr(C)]
pub struct ModelLoadParams {
    pub struct_size: u64,
    pub backend: c_int,
    pub device: *mut RawDevice,
    pub no_mmap: bool,
    pub metadata_only: bool,
}

#[repr(C)]
pub struct SessionParams {
    pub struct_size: u64,
    pub n_threads: c_int,
    pub kv_type: c_int,
    pub n_ctx: i32,
}

#[repr(C)]
pub struct RunParams {
    pub struct_size: u64,
    pub task: c_int,
    pub timestamps: c_int,
    pub pnc: c_int,
    pub itn: c_int,
    pub diarize: c_int,
    pub language: *const c_char,
    pub target_language: *const c_char,
    pub keep_special_tags: bool,
    pub family: *const Ext,
    pub spec_k_drafts: i32,
    pub vocabulary: *const *const c_char,
    pub n_vocabulary: i32,
    pub prompt: *const c_char,
    pub prefix: *const c_char,
    pub transcript_style: c_int,
}

#[repr(C)]
pub struct WhisperRunExt {
    pub ext: Ext,
    pub initial_prompt: *const c_char,
    pub prompt_tokens: *const i32,
    pub n_prompt_tokens: usize,
    pub prompt_condition: c_int,
    pub condition_on_prev_tokens: bool,
    pub max_prev_context_tokens: i32,
    pub temperature: f32,
    pub temperature_inc: f32,
    pub compression_ratio_thold: f32,
    pub logprob_thold: f32,
    pub no_speech_thold: f32,
    pub seed: u32,
    pub max_initial_timestamp: f32,
}

#[repr(C)]
pub struct RawSegment {
    pub struct_size: u64,
    pub t0_ms: i64,
    pub t1_ms: i64,
    pub first_word: c_int,
    pub n_words: c_int,
    pub first_token: c_int,
    pub n_tokens: c_int,
    pub text: *const c_char,
    pub speaker_id: i32,
}

#[repr(C)]
pub struct RawTimings {
    pub struct_size: u64,
    pub load_ms: f32,
    pub mel_ms: f32,
    pub encode_ms: f32,
    pub decode_ms: f32,
}

#[repr(C)]
pub struct VadSessionParams {
    pub struct_size: u64,
    pub n_threads: i32,
}

#[repr(C)]
pub struct VadParams {
    pub struct_size: u64,
    pub threshold: f64,
    pub neg_threshold: f64,
    pub min_speech_ms: i32,
    pub min_silence_ms: i32,
    pub speech_pad_ms: i32,
    pub max_speech_ms: i32,
}

#[repr(C)]
pub struct VadResult {
    pub struct_size: u64,
    pub n_probs: i32,
    pub first_frame: i64,
    pub n_segments: i32,
}

#[repr(C)]
pub struct VadSegment {
    pub struct_size: u64,
    pub start_sample: i64,
    pub end_sample: i64,
}

#[repr(C)]
pub struct DiarizeSessionParams {
    pub struct_size: u64,
    pub n_threads: i32,
}

#[repr(C)]
pub struct DiarizeParams {
    pub struct_size: u64,
    pub family: *const Ext,
}

#[repr(C)]
pub struct SpeakerSegment {
    pub struct_size: u64,
    pub t0_ms: i64,
    pub t1_ms: i64,
    pub speaker_id: i32,
    pub p: f32,
}

pub type LogCallback = unsafe extern "C" fn(level: c_int, message: *const c_char, data: *mut c_void);
pub type AbortCallback = unsafe extern "C" fn(data: *mut c_void) -> bool;

macro_rules! engine_api {
    ($(fn $name:ident($($argument:ident: $kind:ty),* $(,)?) $(-> $result:ty)?;)*) => {
        /// Function pointers resolved from the engine library.
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($argument: $kind),*) $(-> $result)?,)*
            // Declared last so it is dropped after nothing else can use it.
            _library: Library,
        }

        impl Api {
            /// # Safety
            /// `library` must be a transcribe.cpp build whose exported
            /// functions have the signatures declared in this module.
            unsafe fn resolve(library: Library) -> Result<Self, libloading::Error> {
                Ok(Self {
                    $($name: *library.get(concat!(stringify!($name), "\0").as_bytes())?,)*
                    _library: library,
                })
            }
        }
    };
}

engine_api! {
    fn transcribe_status_string(status: c_int) -> *const c_char;
    fn transcribe_version() -> *const c_char;
    fn transcribe_abi_struct_size(which: c_int) -> usize;
    fn transcribe_log_set(callback: Option<LogCallback>, data: *mut c_void);
    fn transcribe_init_backends(artifact_dir: *const c_char) -> Status;

    fn transcribe_device_count() -> c_int;
    fn transcribe_device_get(index: c_int) -> *mut RawDevice;
    fn transcribe_device_info_init(info: *mut RawDeviceInfo);
    fn transcribe_device_get_info(device: *mut RawDevice, info: *mut RawDeviceInfo) -> Status;

    fn transcribe_model_load_params_init(params: *mut ModelLoadParams);
    fn transcribe_model_load_file(
        path: *const c_char,
        params: *const ModelLoadParams,
        model: *mut *mut RawModel,
    ) -> Status;
    fn transcribe_model_free(model: *mut RawModel);
    fn transcribe_model_device(model: *const RawModel) -> *mut RawDevice;
    fn transcribe_model_arch_string(model: *const RawModel) -> *const c_char;
    fn transcribe_model_backend(model: *const RawModel) -> *const c_char;
    fn transcribe_model_accepts_ext_kind(model: *const RawModel, slot: c_int, kind: u32) -> bool;

    fn transcribe_session_params_init(params: *mut SessionParams);
    fn transcribe_session_init(
        model: *mut RawModel,
        params: *const SessionParams,
        session: *mut *mut RawSession,
    ) -> Status;
    fn transcribe_session_free(session: *mut RawSession);
    fn transcribe_set_abort_callback(
        session: *mut RawSession,
        callback: Option<AbortCallback>,
        data: *mut c_void,
    );

    fn transcribe_run_params_init(params: *mut RunParams);
    fn transcribe_whisper_run_ext_init(ext: *mut WhisperRunExt);
    fn transcribe_run(
        session: *mut RawSession,
        pcm: *const f32,
        samples: c_int,
        params: *const RunParams,
    ) -> Status;
    fn transcribe_full_text(session: *const RawSession) -> *const c_char;
    fn transcribe_detected_language(session: *const RawSession) -> *const c_char;
    fn transcribe_n_segments(session: *const RawSession) -> c_int;
    fn transcribe_segment_init(segment: *mut RawSegment);
    fn transcribe_get_segment(
        session: *const RawSession,
        index: c_int,
        segment: *mut RawSegment,
    ) -> Status;
    fn transcribe_timings_init(timings: *mut RawTimings);
    fn transcribe_get_timings(session: *const RawSession, timings: *mut RawTimings) -> Status;

    fn transcribe_vad_session_params_init(params: *mut VadSessionParams);
    fn transcribe_vad_session_init(
        model: *mut RawModel,
        params: *const VadSessionParams,
        session: *mut *mut RawVadSession,
    ) -> Status;
    fn transcribe_vad_session_free(session: *mut RawVadSession);
    fn transcribe_vad_params_init(params: *mut VadParams);
    fn transcribe_vad_run(
        session: *mut RawVadSession,
        pcm: *const f32,
        samples: c_int,
        params: *const VadParams,
    ) -> Status;
    fn transcribe_vad_stream_feed(
        session: *mut RawVadSession,
        pcm: *const f32,
        samples: c_int,
    ) -> Status;
    fn transcribe_vad_stream_reset(session: *mut RawVadSession);
    fn transcribe_vad_result_init(result: *mut VadResult);
    fn transcribe_vad_get_result(session: *const RawVadSession, result: *mut VadResult) -> Status;
    fn transcribe_vad_probs(session: *const RawVadSession) -> *const f32;
    fn transcribe_vad_segment_init(segment: *mut VadSegment);
    fn transcribe_vad_get_segment(
        session: *const RawVadSession,
        index: c_int,
        segment: *mut VadSegment,
    ) -> Status;

    fn transcribe_diarize_session_params_init(params: *mut DiarizeSessionParams);
    fn transcribe_diarize_session_init(
        model: *mut RawModel,
        params: *const DiarizeSessionParams,
        session: *mut *mut RawDiarizeSession,
    ) -> Status;
    fn transcribe_diarize_session_free(session: *mut RawDiarizeSession);
    fn transcribe_diarize_params_init(params: *mut DiarizeParams);
    fn transcribe_diarize_run(
        session: *mut RawDiarizeSession,
        pcm: *const f32,
        samples: c_int,
        params: *const DiarizeParams,
    ) -> Status;
    fn transcribe_diarize_n_segments(session: *const RawDiarizeSession) -> c_int;
    fn transcribe_speaker_segment_init(segment: *mut SpeakerSegment);
    fn transcribe_diarize_get_segment(
        session: *const RawDiarizeSession,
        index: c_int,
        segment: *mut SpeakerSegment,
    ) -> Status;
}

/// `(transcribe_abi_struct index, our size, name)` for every struct we pass.
fn layout_table() -> [(c_int, usize, &'static str); 13] {
    use std::mem::size_of;
    [
        (0, size_of::<ModelLoadParams>(), "model_load_params"),
        (1, size_of::<SessionParams>(), "session_params"),
        (2, size_of::<RunParams>(), "run_params"),
        (5, size_of::<RawTimings>(), "timings"),
        (6, size_of::<RawSegment>(), "segment"),
        (12, size_of::<Ext>(), "ext"),
        (13, size_of::<RawDeviceInfo>(), "device_info"),
        (14, size_of::<SpeakerSegment>(), "speaker_segment"),
        (17, size_of::<DiarizeSessionParams>(), "diarize_session_params"),
        (18, size_of::<DiarizeParams>(), "diarize_params"),
        (25, size_of::<VadSessionParams>(), "vad_session_params"),
        (26, size_of::<VadParams>(), "vad_params"),
        (27, size_of::<VadResult>(), "vad_result"),
    ]
}

impl Api {
    pub fn open(library_path: &Path) -> Result<Self, String> {
        // SAFETY: loading runs the library's initialisers. The file is the
        // engine Bolo's installer verified by SHA-256 before unpacking.
        let library = unsafe { open_library(library_path) }.map_err(|error| error.to_string())?;
        // SAFETY: signatures are declared from the v0.6 header, and the layout
        // check below rejects a library that disagrees with them.
        let api = unsafe { Self::resolve(library) }.map_err(|error| error.to_string())?;
        api.verify_layout()?;
        Ok(api)
    }

    fn verify_layout(&self) -> Result<(), String> {
        for (index, ours, name) in layout_table() {
            // SAFETY: a pure query with no preconditions.
            let theirs = unsafe { (self.transcribe_abi_struct_size)(index) };
            if theirs != ours {
                return Err(format!(
                    "engine ABI mismatch in {name}: this build expects {ours} bytes, \
                     the library uses {theirs}. Reinstall the engine with the version Bolo pins."
                ));
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
unsafe fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    // LOAD_WITH_ALTERED_SEARCH_PATH: resolve ggml.dll and ggml-base.dll from
    // the engine folder instead of the process folder.
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
    libloading::os::windows::Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH).map(Library::from)
}

#[cfg(not(windows))]
unsafe fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    Library::new(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sizes published in transcribe.cpp v0.6.0's generated bindings.
    #[test]
    fn struct_sizes_match_the_published_bindings() {
        assert_eq!(std::mem::size_of::<Ext>(), 16);
        assert_eq!(std::mem::size_of::<RawDeviceInfo>(), 72);
        assert_eq!(std::mem::size_of::<ModelLoadParams>(), 32);
        assert_eq!(std::mem::size_of::<SessionParams>(), 24);
        assert_eq!(std::mem::size_of::<RunParams>(), 112);
        assert_eq!(std::mem::size_of::<WhisperRunExt>(), 80);
        assert_eq!(std::mem::size_of::<RawSegment>(), 56);
        assert_eq!(std::mem::size_of::<RawTimings>(), 24);
        assert_eq!(std::mem::size_of::<VadParams>(), 40);
        assert_eq!(std::mem::size_of::<VadResult>(), 32);
        assert_eq!(std::mem::size_of::<VadSegment>(), 24);
        assert_eq!(std::mem::size_of::<SpeakerSegment>(), 32);
    }
}
