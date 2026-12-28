//! Boosts a recording as Bolo does it with a microphone, to listen to the result or
//! to measure what it changes:
//!
//!     cargo run -p bolo-audio --example boost -- quiet.wav loud.wav

use std::path::Path;

use bolo_audio::boost::Booster;
use bolo_audio::{decode, ms_to_samples, recorder};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let (Some(input), Some(output)) = (arguments.next(), arguments.next()) else {
        return Err("Two files are needed: a recording, and where the result goes.".into());
    };
    let mut samples = decode::decode_file(Path::new(&input))?;
    let mut booster = Booster::default();
    for (index, block) in samples.chunks_mut(ms_to_samples(10)).enumerate() {
        booster.process(block);
        if index % 50 == 49 {
            let voice = booster
                .voice_db()
                .map_or("no voice yet".into(), |level| format!("voice {level:.0} dB"));
            println!(
                "{:>5.1} s  {voice}, boost {:.0} dB",
                (index + 1) as f32 / 100.0,
                booster.boost_db()
            );
        }
    }
    recorder::save_wav(Path::new(&output), &samples)?;
    Ok(())
}
