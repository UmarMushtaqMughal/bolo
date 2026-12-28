//! The boost of the microphone during a dictation: first the input volume of the
//! system, as far as it goes, and the rest by calculation.
//!
//! The input volume is the better half, because it makes the voice louder and not
//! what the electronics add to it. It belongs to the user, though, so it goes back
//! to where it was after every dictation. A meeting is left to calculation: there
//! the others would hear the volume jump.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use bolo_audio::boost::Booster;
use bolo_audio::capture;
use bolo_core::config::AudioConfig;
use bolo_core::Paths;
use bolo_platform::{Desktop, InputVolume};
use serde::{Deserialize, Serialize};

/// A smaller change of the input volume does not matter.
const WORTH_IT_DB: f32 = 1.0;
/// The system rounds to its own steps.
const SAME_DB: f32 = 0.5;

pub struct MicrophoneBoost {
    desktop: Arc<dyn Desktop>,
    /// What to put right if Bolo ends before it could.
    note: PathBuf,
    booster: Booster,
    is_on: bool,
    /// The microphone that the booster knows.
    device: String,
    raised: Option<Raised>,
}

/// The input volume is not where the user left it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Raised {
    device: String,
    before_db: f32,
    now_db: f32,
}

impl MicrophoneBoost {
    pub fn new(desktop: Arc<dyn Desktop>, paths: &Paths) -> Self {
        let boost = Self {
            desktop,
            note: paths.root().join("input-volume.json"),
            booster: Booster::default(),
            is_on: false,
            device: String::new(),
            raised: None,
        };
        let left_over = fs::read(&boost.note)
            .ok()
            .and_then(|text| serde_json::from_slice::<Raised>(&text).ok());
        if let Some(raised) = left_over {
            boost.put_back(&raised);
        }
        boost
    }

    /// A recording begins.
    pub fn begin(&mut self, config: &AudioConfig) {
        self.end();
        self.is_on = config.boost;
        let microphone = config.microphone.as_deref();
        if !self.is_on {
            return;
        }
        // A recording that stands in for a microphone has no volume.
        let volume = microphone
            .is_none_or(|id| !capture::is_recording(id))
            .then(|| self.desktop.input_volume(microphone))
            .flatten();
        let device = volume.as_ref().map_or_else(
            || microphone.unwrap_or_default().to_owned(),
            |volume| volume.device.clone(),
        );
        if device != self.device {
            self.booster = Booster::default();
            self.device = device;
        }
        if let Some(volume) = volume.filter(|volume| {
            config.raise_input_volume && !volume.is_muted && volume.share > 0.0 && !self.note.exists()
        }) {
            self.raise(&volume);
        }
    }

    fn raise(&mut self, volume: &InputVolume) {
        let wanted = if self.knows_voice() {
            self.booster.wanted_db()
        } else {
            // At 0 dB a microphone delivers what it hears. More could be too loud
            // for a voice that nobody has heard yet.
            -volume.decibels
        };
        let room = (volume.most_decibels - volume.decibels).max(0.0);
        // Limit the change heard by other apps. Software supplies any remainder.
        let more = wanted.clamp(0.0, room.min(12.0));
        if more < WORTH_IT_DB {
            return;
        }
        let mut raised = Raised {
            device: volume.device.clone(),
            before_db: volume.decibels,
            now_db: volume.decibels + more,
        };
        // Written first: after a crash it has to be there.
        let Ok(text) = serde_json::to_vec(&raised) else {
            return;
        };
        if fs::write(&self.note, text).is_err() {
            return;
        }
        if self.desktop.set_input_volume(&raised.device, raised.now_db) {
            // Use the actual Windows step, not the requested one, for restoration.
            if let Some(now) = self.desktop.input_volume(Some(&raised.device)) {
                if now.device == raised.device && (now.decibels - raised.now_db).abs() <= 1.5 {
                    raised.now_db = now.decibels;
                    if let Ok(text) = serde_json::to_vec(&raised) {
                        let _ = fs::write(&self.note, text);
                    }
                }
            }
            self.booster.volume_changed(raised.now_db - raised.before_db);
            self.raised = Some(raised);
        } else {
            let _ = fs::remove_file(&self.note);
        }
    }

    /// The recording is over: the input volume goes back.
    pub fn end(&mut self) {
        if let Some(raised) = self.raised.take() {
            self.booster.volume_changed(raised.before_db - raised.now_db);
            self.put_back(&raised);
        }
    }

    fn put_back(&self, raised: &Raised) {
        // Somebody may have moved the slider meanwhile. Then it stays there.
        let Some(now) = self.desktop.input_volume(Some(&raised.device)) else {
            return;
        };
        if now.device != raised.device {
            return;
        }
        if (now.decibels - raised.now_db).abs() < SAME_DB
            && !self.desktop.set_input_volume(&raised.device, raised.before_db)
        {
            // Keep the recovery record to retry on the next launch.
            return;
        }
        let _ = fs::remove_file(&self.note);
    }

    /// Without a boost there is nothing to wait for.
    pub fn knows_voice(&self) -> bool {
        !self.is_on || self.booster.voice_db().is_some()
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        if self.is_on {
            self.booster.process(samples);
        }
    }

    pub fn listen(&mut self, samples: &[f32]) {
        self.booster.listen(samples);
    }

    /// For what came in while nothing was known about the voice.
    pub fn make_up(&mut self, samples: &mut [f32]) {
        if self.is_on {
            self.booster.make_up(samples, 0.0);
        }
    }

    /// For what came in before the recording began, and so before the input volume
    /// was raised.
    pub fn make_up_early(&mut self, samples: &mut [f32]) {
        if self.is_on {
            self.booster.make_up(samples, self.raised_db());
        }
    }

    /// Decibels by which the input volume is raised.
    pub fn raised_db(&self) -> f32 {
        self.raised
            .as_ref()
            .map_or(0.0, |raised| raised.now_db - raised.before_db)
    }

    /// Decibels that are added altogether.
    pub fn total_db(&self) -> f32 {
        if self.is_on {
            self.raised_db() + self.booster.boost_db()
        } else {
            0.0
        }
    }
}

impl Drop for MicrophoneBoost {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use bolo_platform::{AppInfo, Connection, InsertOptions, Permission, Result};

    use super::*;

    /// A computer with one microphone and nothing else.
    struct Microphone(Mutex<InputVolume>);

    impl Microphone {
        fn at(decibels: f32) -> Arc<Self> {
            Arc::new(Self(Mutex::new(InputVolume {
                device: "array".into(),
                share: 0.34,
                decibels,
                most_decibels: 20.0,
                is_muted: false,
            })))
        }

        fn volume(&self) -> f32 {
            self.0.lock().unwrap().decibels
        }
    }

    impl Desktop for Microphone {
        fn input_volume(&self, _: Option<&str>) -> Option<InputVolume> {
            Some(self.0.lock().unwrap().clone())
        }
        fn set_input_volume(&self, device: &str, decibels: f32) -> bool {
            assert_eq!(device, "array");
            self.0.lock().unwrap().decibels = decibels;
            true
        }
        fn foreground_app(&self) -> Option<AppInfo> {
            None
        }
        fn insert(&self, _: &str, _: &InsertOptions) -> Result<()> {
            Ok(())
        }
        fn selected_text(&self) -> Result<Option<String>> {
            Ok(None)
        }
        fn clipboard_text(&self) -> Option<String> {
            None
        }
        fn copy(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn permissions(&self) -> Vec<Permission> {
            Vec::new()
        }
        fn open_permission_settings(&self, _: &str) {}
        fn adopt(&self, _: u32) {}
        fn set_start_with_system(&self, _: bool) -> Result<()> {
            Ok(())
        }
        fn reveal(&self, _: &std::path::Path) {}
        fn open_page(&self, _: &str) {}
        fn connections(&self) -> Option<Vec<Connection>> {
            None
        }
    }

    fn folder(name: &str) -> Paths {
        let root = std::env::temp_dir().join(format!("bolo-boost-{}-{name}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        Paths::at(root)
    }

    /// A tone that swells and fades like syllables, as the microphone delivers it.
    fn voice(decibels: f32) -> Vec<f32> {
        (0..32_000)
            .map(|index| {
                let time = index as f32 / 16_000.0;
                let swell = (time * 9.0).sin().max(0.0);
                (time * 150.0 * std::f32::consts::TAU).sin() * swell * 10f32.powf((decibels + 3.0) / 20.0)
            })
            .collect()
    }

    fn hardware_boost() -> AudioConfig {
        AudioConfig {
            raise_input_volume: true,
            ..AudioConfig::default()
        }
    }

    #[test]
    fn hardware_changes_require_consent_and_never_override_a_mute() {
        let paths = folder("consent");
        let microphone = Microphone::at(-10.0);
        let mut boost = MicrophoneBoost::new(microphone.clone(), &paths);
        boost.begin(&AudioConfig::default());
        assert_eq!(microphone.volume(), -10.0);
        microphone.0.lock().unwrap().is_muted = true;
        boost.begin(&hardware_boost());
        assert_eq!(microphone.volume(), -10.0);
        microphone.0.lock().unwrap().is_muted = false;
        microphone.0.lock().unwrap().share = 0.0;
        boost.begin(&hardware_boost());
        assert_eq!(microphone.volume(), -10.0);
        fs::remove_dir_all(paths.root()).unwrap();
    }

    #[test]
    fn the_volume_is_raised_for_a_quiet_voice_and_goes_back() {
        let paths = folder("raise");
        let microphone = Microphone::at(-3.0);
        let mut boost = MicrophoneBoost::new(microphone.clone(), &paths);
        let config = hardware_boost();

        // Nobody has spoken yet: not more than the microphone delivers by itself.
        boost.begin(&config);
        assert_eq!(microphone.volume(), 0.0);
        boost.process(&mut voice(-47.0));
        assert!(boost.total_db() > 20.0, "{}", boost.total_db());
        boost.end();
        assert_eq!(microphone.volume(), -3.0);

        // Now it is known: as far as it goes, and the rest by calculation.
        boost.begin(&config);
        assert_eq!(microphone.volume(), 9.0);
        assert!((23.0..34.0).contains(&boost.total_db()), "{}", boost.total_db());
        boost.end();
        assert_eq!(microphone.volume(), -3.0);
        fs::remove_dir_all(paths.root()).unwrap();
    }

    #[test]
    fn a_loud_voice_leaves_the_volume_alone() {
        let paths = folder("loud");
        let microphone = Microphone::at(4.0);
        let mut boost = MicrophoneBoost::new(microphone.clone(), &paths);
        let config = hardware_boost();
        for _ in 0..2 {
            boost.begin(&config);
            assert_eq!(microphone.volume(), 4.0);
            boost.process(&mut voice(-18.0));
            assert_eq!(boost.total_db(), 0.0);
            boost.end();
        }
        fs::remove_dir_all(paths.root()).unwrap();
    }

    #[test]
    fn what_the_user_changes_meanwhile_stays() {
        let paths = folder("slider");
        let microphone = Microphone::at(-10.0);
        let mut boost = MicrophoneBoost::new(microphone.clone(), &paths);
        boost.begin(&hardware_boost());
        assert_eq!(microphone.volume(), 0.0);
        microphone.set_input_volume("array", -6.0);
        boost.end();
        assert_eq!(microphone.volume(), -6.0);
        fs::remove_dir_all(paths.root()).unwrap();
    }

    #[test]
    fn a_crash_does_not_leave_it_raised() {
        let paths = folder("crash");
        let microphone = Microphone::at(-10.0);
        let mut boost = MicrophoneBoost::new(microphone.clone(), &paths);
        boost.begin(&hardware_boost());
        assert_eq!(microphone.volume(), 0.0);
        std::mem::forget(boost);
        drop(MicrophoneBoost::new(microphone.clone(), &paths));
        assert_eq!(microphone.volume(), -10.0);
        assert!(!paths.root().join("input-volume.json").exists());
        fs::remove_dir_all(paths.root()).unwrap();
    }

    #[test]
    fn off_means_off() {
        let paths = folder("off");
        let microphone = Microphone::at(-10.0);
        let mut boost = MicrophoneBoost::new(microphone.clone(), &paths);
        let off = AudioConfig {
            boost: false,
            ..AudioConfig::default()
        };
        boost.begin(&off);
        let quiet = voice(-50.0);
        let mut samples = quiet.clone();
        boost.process(&mut samples);
        assert!(samples == quiet);
        assert_eq!((microphone.volume(), boost.total_db()), (-10.0, 0.0));

        // Only the half that is not the system's.
        boost.begin(&AudioConfig {
            raise_input_volume: false,
            ..AudioConfig::default()
        });
        assert_eq!(microphone.volume(), -10.0);
        boost.process(&mut samples);
        assert!(boost.total_db() > 20.0);
        fs::remove_dir_all(paths.root()).unwrap();
    }
}
