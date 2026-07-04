//! M0 T0.1 — verify whisper-rs can load a ggml model and transcribe a WAV.
//! Run: cargo run --example spike_whisper -- <model.bin> <audio.wav>

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let model = args.next().expect("usage: spike_whisper <model.bin> <audio.wav>");
    let wav = args.next().expect("usage: spike_whisper <model.bin> <audio.wav>");

    // Read WAV → 16kHz mono f32.
    let mut reader = hound::WavReader::open(&wav)?;
    let spec = reader.spec();
    println!("WAV: {} Hz, {} ch, {:?}", spec.sample_rate, spec.channels, spec.sample_format);
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect(),
        hound::SampleFormat::Float => reader.samples::<f32>().map(|s| s.unwrap()).collect(),
    };

    let ctx = WhisperContext::new_with_params(&model, WhisperContextParameters::default())?;
    let mut state = ctx.create_state()?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("auto"));
    params.set_print_progress(false);
    params.set_print_realtime(false);

    state.full(params, &samples)?;

    let n = state.full_n_segments()?;
    print!("TRANSCRIPT: ");
    for i in 0..n {
        print!("{}", state.full_get_segment_text(i)?);
    }
    println!();
    Ok(())
}
