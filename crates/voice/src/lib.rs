#[cfg(feature = "mlx")]
pub mod bpe;
pub mod learn;
#[cfg(feature = "mlx")]
pub mod mel;
#[cfg(feature = "mlx")]
pub mod mlx_ffi;
#[cfg(feature = "mlx")]
pub mod qwen3_mlx;
pub mod session;
pub mod worker;
pub mod writing;
use anyhow::Result;
use std::io::Cursor;
pub fn wav(samples: &[i16]) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(
        &mut buf,
        hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for x in samples {
        w.write_sample(*x)?;
    }
    w.finalize()?;
    Ok(buf.into_inner())
}
