use anyhow::{ensure, Result};
use voice::{
    worker::{Engine, Worker},
    writing::{compose, Connection, Protocol},
};
#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    ensure!(
        args.len() == 5,
        "replay <worker> <model directory or apple> <16k mono s16 wav> <loopback port>"
    );
    let mut r = hound::WavReader::open(&args[3])?;
    ensure!(
        r.spec().sample_rate == 16000 && r.spec().channels == 1 && r.spec().bits_per_sample == 16,
        "Expected mono 16kHz 16bit PCM"
    );
    let pcm = r.samples::<i16>().collect::<Result<Vec<_>, _>>()?;
    let mut w = Worker::open(Engine {
        exe: args[1].clone().into(),
        model: (args[2] != "apple").then(|| args[2].clone().into()),
        language: "zh-CN".into(),
    })
    .await?;
    let raw = w.recognize(&pcm, "").await?;
    ensure!(!raw.is_empty(), "No speech");
    for protocol in [Protocol::Openai, Protocol::Anthropic] {
        let c = Connection {
            id: "local".into(),
            name: "local".into(),
            protocol,
            model: "local".into(),
            base_url: format!("http://127.0.0.1:{}/v1", args[4].parse::<u16>()?),
        };
        let draft = compose(raw.clone(), Some((&c, "")), "", 60).await;
        println!("{:?}: {}", c.protocol, serde_json::to_string(&draft)?);
        ensure!(draft.fallback.is_none(), "Rewrite failed");
    }
    Ok(())
}
