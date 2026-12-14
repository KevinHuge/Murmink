use anyhow::{anyhow, bail, ensure, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SizedSample,
};
use rubato::{FftFixedInOut, Resampler};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{sync_channel, SyncSender},
    Arc,
};

pub const PCM_RATE: usize = 16_000;

pub struct Mic {
    pub stop: SyncSender<()>,
    pub result: tokio::sync::oneshot::Receiver<Result<Vec<i16>>>,
}

pub fn devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}
pub fn mono(src: &[f32], rate: usize) -> Result<Vec<i16>> {
    ensure!(rate > 0 && src.len() >= rate / 8, "Recording too short");
    ensure!(src.len() <= rate * 300, "Recording exceeds 5 minutes");
    let mut dest = Vec::new();
    let quant = |x: &f32| (x.clamp(-1., 1.) * 32767.) as i16;
    if rate == PCM_RATE {
        dest.extend(src.iter().map(quant));
        return Ok(dest);
    }
    let mut r = FftFixedInOut::<f32>::new(rate, PCM_RATE, 1024, 1)?;
    let size = r.input_frames_next();
    for chunk in src.chunks(size) {
        let mut b = chunk.to_vec();
        b.resize(size, 0.);
        dest.extend(r.process(&[b], None)?[0].iter().map(quant));
    }
    let len = src.len() * PCM_RATE / rate;
    let delay = r.output_delay();
    while dest.len() < len + delay {
        dest.extend(r.process(&[vec![0.; size]], None)?[0].iter().map(quant));
    }
    Ok(dest[delay..delay + len].to_vec())
}
fn stream<T: SizedSample + Send + 'static>(
    d: &cpal::Device,
    c: &cpal::StreamConfig,
    tx: SyncSender<Vec<f32>>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    use cpal::Sample;
    let channels = c.channels as usize;
    let fail = failed.clone();
    Ok(d.build_input_stream(
        c,
        move |b: &[T], _| {
            let v = b
                .chunks_exact(channels)
                .map(|frame| {
                    frame.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / channels as f32
                })
                .collect();
            if tx.try_send(v).is_err() {
                failed.store(true, Ordering::Release)
            }
        },
        move |_| fail.store(true, Ordering::Release),
        None,
    )?)
}
pub fn start(
    device: String,
    level: impl Fn(u32) + Send + 'static,
    fail: impl Fn(String) + Send + 'static,
    at_limit: impl Fn() + Send + 'static,
) -> Mic {
    let (stop, rx) = sync_channel(1);
    let (tx, result) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let run = || -> Result<Vec<i16>> {
            #[cfg(target_os = "macos")]
            ensure!(
                crate::platform::request_mic(),
                "Allow microphone access in System Settings / 请在系统设置中允许麦克风访问"
            );
            ensure!(
                matches!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)),
                "Stopped before microphone was ready"
            );
            let host = cpal::default_host();
            let d = if device.is_empty() {
                host.default_input_device()
            } else {
                host.input_devices()?
                    .find(|d| d.name().ok().as_deref() == Some(device.as_str()))
            }
            .ok_or_else(|| anyhow!("Microphone unavailable"))?;
            let cfg = d.default_input_config()?;
            let c = cfg.config();
            let rate = c.sample_rate.0 as usize;
            let (frames, queue) = sync_channel(128);
            let failed = Arc::new(AtomicBool::new(false));
            let audio = match cfg.sample_format() {
                cpal::SampleFormat::F32 => stream::<f32>(&d, &c, frames, failed.clone())?,
                cpal::SampleFormat::I16 => stream::<i16>(&d, &c, frames, failed.clone())?,
                cpal::SampleFormat::U16 => stream::<u16>(&d, &c, frames, failed.clone())?,
                _ => bail!("Unsupported sample format"),
            };
            audio.play()?;
            let mut all = Vec::new();
            let mut tick = std::time::Instant::now();
            let mut received = tick;
            while matches!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                ensure!(
                    !failed.load(Ordering::Acquire),
                    "Audio interrupted or queue full"
                );
                if let Ok(b) = queue.recv_timeout(std::time::Duration::from_millis(40)) {
                    received = std::time::Instant::now();
                    if tick.elapsed().as_millis() > 50 {
                        level((b.iter().fold(0f32, |m, x| m.max(x.abs())) * 220.).min(100.) as u32);
                        tick = std::time::Instant::now()
                    }
                    all.extend(b);
                }
                ensure!(
                    received.elapsed().as_secs() < 5,
                    "No audio data from microphone"
                );
                if all.len() >= rate * 300 {
                    at_limit();
                    break;
                }
            }
            drop(audio);
            for b in queue.try_iter() {
                all.extend(b)
            }
            all.truncate(rate * 300);
            ensure!(all.iter().any(|v| v.abs() > 0.0005), "No microphone signal");
            mono(&all, rate)
        };
        let r = run();
        if let Err(e) = &r {
            fail(e.to_string())
        }
        let _ = tx.send(r);
    });
    Mic { stop, result }
}
// Downmix as frames arrive, so multi-channel exports need only one mono buffer.
pub fn read_wav(path: std::path::PathBuf) -> Result<Vec<i16>> {
    let mut w = hound::WavReader::open(path)?;
    let spec = w.spec();
    ensure!(
        (1..=8).contains(&spec.channels)
            && (8000..=192000).contains(&spec.sample_rate)
            && w.duration() <= spec.sample_rate * 300,
        "WAV: 8–192 kHz, max 5 minutes"
    );
    let mut signal = Vec::with_capacity(w.duration() as usize);
    let mut frame = 0.0;
    let mut count = 0;
    let mut push = |v: f32| -> Result<()> {
        ensure!(v.is_finite(), "Invalid sample");
        frame += v;
        count += 1;
        if count == spec.channels {
            signal.push(frame / spec.channels as f32);
            frame = 0.0;
            count = 0;
        }
        Ok(())
    };
    match spec.sample_format {
        hound::SampleFormat::Int => {
            let scale = 2f32.powi(spec.bits_per_sample as i32 - 1);
            for x in w.samples::<i32>() {
                push(x? as f32 / scale)?
            }
        }
        hound::SampleFormat::Float => {
            for x in w.samples::<f32>() {
                push(x?)?
            }
        }
    }
    ensure!(
        count == 0 && signal.iter().any(|v| v.abs() > 0.0005),
        "Incomplete or silent WAV"
    );
    mono(&signal, spec.sample_rate as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resample_duration_and_amplitude() {
        for rate in [8000, 16000, 44100, 48000, 96000] {
            let signal: Vec<_> = (0..rate)
                .map(|i| 0.5 * (std::f32::consts::TAU * 440. * i as f32 / rate as f32).sin())
                .collect();
            let converted = mono(&signal, rate).unwrap();
            assert_eq!(converted.len(), 16000);
            assert!((16000..17000).contains(&converted.iter().copied().max().unwrap()));
        }
    }
    #[test]
    fn rejects_short_or_long_frames() {
        assert!(mono(&[0.; 10], 16000).is_err());
        assert!(mono(&vec![0.; 8000 * 300 + 1], 8000).is_err());
    }
}
