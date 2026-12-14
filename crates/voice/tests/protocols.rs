//! Verify the bytes on the wire with synthetic data only. No vendor key is read.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};
use voice::writing::{compose, Connection, Protocol};

fn serve(
    protocol: Protocol,
    code: u16,
    body: &'static str,
) -> (Connection, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let c = Connection {
        id: "id".into(),
        name: "local".into(),
        protocol,
        base_url: format!("http://{}/v1", listener.local_addr().unwrap()),
        model: "test-model".into(),
    };
    let request = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert!(reader.read_line(&mut headers).unwrap() > 0)
        }
        let len = headers
            .lines()
            .find_map(|x| {
                x.to_lowercase()
                    .strip_prefix("content-length: ")?
                    .parse::<usize>()
                    .ok()
            })
            .unwrap();
        let mut data = vec![0; len];
        reader.read_exact(&mut data).unwrap();
        if code == 0 {
            thread::sleep(Duration::from_millis(1200));
        } else {
            write!(socket,"HTTP/1.1 {code} Reply\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
        headers + &String::from_utf8_lossy(&data)
    });
    (c, request)
}
#[tokio::test]
async fn chat_headers_and_dictionary_prior() {
    let (c, r) = serve(
        Protocol::Openai,
        200,
        r#"{"choices":[{"finish_reason":"stop","message":{"content":"Use Redis and PostgreSQL."}}]}"#,
    );
    let d = compose(
        "Use read is and post gray sql".into(),
        Some((&c, "fake")),
        "Redis\nPostgreSQL\nredis",
        4,
    )
    .await;
    assert_eq!(d.text, "Use Redis and PostgreSQL.");
    assert!(d.fallback.is_none());
    let req = r.join().unwrap();
    assert!(req.starts_with("POST /v1/chat/completions "));
    assert!(
        req.contains("authorization: Bearer fake")
            && req.contains("Redis, PostgreSQL")
            && !req.contains("PostgreSQL, redis")
    );
    assert!(req.contains("test-model"));
}
#[tokio::test]
async fn messages_joins_text_only() {
    let (c, r) = serve(
        Protocol::Anthropic,
        200,
        r#"{"stop_reason":"end_turn","content":[{"type":"thinking","thinking":"private"},{"type":"text","text":"Good "},{"type":"text","text":"morning!"}]}"#,
    );
    let d = compose("Good morning".into(), Some((&c, "fake")), "", 4).await;
    assert_eq!(d.text, "Good morning!");
    let req = r.join().unwrap();
    assert!(
        req.starts_with("POST /v1/messages ")
            && req.contains("x-api-key: fake")
            && req.contains("anthropic-version: 2023-06-01")
            && !req.contains("authorization:")
    );
}
#[tokio::test]
async fn sends_multipart_pcm() {
    let (c, r) = serve(Protocol::Transcription, 200, r#"{"text":"你好"}"#);
    assert_eq!(
        c.speech("fake", &[100; 1600], "zh-CN").await.unwrap(),
        "你好"
    );
    let req = r.join().unwrap();
    for value in [
        "POST /v1/audio/transcriptions ",
        "multipart/form-data",
        "speech.wav",
        "RIFF",
        "WAVE",
        "test-model",
        "\r\nzh\r\n",
    ] {
        assert!(req.contains(value), "{value}")
    }
}
#[tokio::test]
async fn short_greetings_still_use_the_configured_editor() {
    let (c, request) = serve(
        Protocol::Openai,
        200,
        r#"{"choices":[{"finish_reason":"stop","message":{"content":"哈喽。"}}]}"#,
    );
    let raw = "哈喽，哈喽，哈喽。";
    let edited = compose(raw.into(), Some((&c, "fake")), "", 4).await;
    assert!(request.join().unwrap().contains(raw));
    assert_eq!(edited.text, "哈喽。");
    assert!(edited.fallback.is_none());
}

#[tokio::test]
async fn failures_keep_retry_input_but_never_produce_output() {
    for (code, body) in [
        (0, ""),
        (429, "rate limited"),
        (401, "bad key"),
        (200, "broken"),
        (
            200,
            r#"{"choices":[{"finish_reason":"length","message":{"content":"10"}}]}"#,
        ),
        (
            200,
            r#"{"choices":[{"finish_reason":"stop","message":{"content":"The sky appears blue because atmospheric molecules scatter shorter blue wavelengths more strongly."}}]}"#,
        ),
    ] {
        let (c, r) = serve(Protocol::Openai, code, body);
        let d = compose("Why is the sky blue?".into(), Some((&c, "fake")), "", 1).await;
        assert!(d.fallback.is_some());
        assert_eq!(d.raw, "Why is the sky blue?");
        assert!(d.text.is_empty());
        r.join().unwrap();
    }
}
#[tokio::test]
async fn custom_instruction_reaches_each_system_message() {
    for (protocol, body) in [
        (
            Protocol::Openai,
            r#"{"choices":[{"finish_reason":"stop","message":{"content":"Hello."}}]}"#,
        ),
        (
            Protocol::Anthropic,
            r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"Hello."}]}"#,
        ),
    ] {
        let (c, r) = serve(protocol, 200, body);
        let draft = voice::writing::compose_with_prompt(
            "hello".into(),
            Some((&c, "")),
            "",
            4,
            "My own instruction",
        )
        .await;
        assert!(draft.fallback.is_none());
        let wire = r.join().unwrap();
        let payload: serde_json::Value =
            serde_json::from_str(wire.split_once("\r\n\r\n").unwrap().1).unwrap();
        let system = if c.protocol == Protocol::Anthropic {
            &payload["system"]
        } else {
            &payload["messages"][0]["content"]
        };
        assert_eq!(system, "My own instruction");
        assert_eq!(
            payload["messages"].as_array().unwrap().last().unwrap()["content"],
            "hello"
        );
    }
}

#[tokio::test]
async fn automatic_transcription_does_not_force_language() {
    let (c, r) = serve(Protocol::Transcription, 200, r#"{"text":"打开 GitHub"}"#);
    assert_eq!(
        c.speech("fake", &[100; 1600], "").await.unwrap(),
        "打开 GitHub"
    );
    assert!(!r.join().unwrap().contains("name=\"language\""));
}
