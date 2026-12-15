# Murmink user guide

[Overview](../README.md) · [中文使用指南](zh-CN.md)

A free desktop dictation tool. Press a shortcut, speak, then press again to transcribe. Keep the result local, or connect a writing model to resolve self-corrections and clean up the text. The app opens without waiting for a local inference process.

This is a development preview. The macOS app has been exercised with WAV files. The Windows and Linux targets still need native runtime testing. The repository includes a [native build matrix](../.github/workflows/desktop.yml).

## Build and run

Use stable Rust, Node 24 or newer and pnpm 11. Building requires network access for dependencies and the sherpa-onnx native runtime. On Apple silicon macOS, install `mlx-c` (`brew install mlx-c`) to compile and bundle the native MLX GPU worker (`voice-asr-mlx`).

- macOS requires the macOS 26 SDK with Swift 6.2 or newer to compile the speech adapter. The adapter checks OS and language resources at runtime.
- Windows x64 uses MSVC with Desktop development with C++, the Windows SDK and WebView2.
- Ubuntu 24.04 dependencies are listed in the [CI workflow](../.github/workflows/desktop.yml). Use a desktop session with an audio input and a Secret Service provider to store keys.

```sh
pnpm install --frozen-lockfile
pnpm desktop --release
cargo test --workspace --release --locked --features local
```

Open **target/release/Murmink.app** on macOS. It is ad-hoc signed for local testing. On Windows or Linux start **target/release/voice-input** (with .exe on Windows). Keep **voice-asr** alongside it. Omit the release flag for debug builds. The build script assembles the helper binaries as well as the desktop UI. Running Vite alone does not provide the native commands.

## Try it

1. Murmink defaults to **Qwen3-ASR 1.7B** and starts downloading it automatically if not yet installed. Open **Model library → Speech** to switch to Qwen3-ASR 0.6B, or select Apple Speech on macOS 26+ as a built-in fallback (follows the system locale and needs installed speech assets). On Apple silicon Macs, Qwen3-ASR runs on the Metal GPU via bundled MLX (1.61 GB for 1.7B, 1.01 GB for 0.6B); on Windows and Linux, the ONNX worker auto-detects local GPUs (CUDA / DirectML) with automatic CPU fallback. Remote transcription omits the language hint. Use **Search online** to find compatible downloads, **Add from link** for a known repository or archive and **Import folder** for a local MLX or ONNX directory. **Use** switches an installed speech model immediately when dictation is idle.
2. **Open WAV** on the dictation page to preview an audio file without microphone access. The app accepts PCM or float WAV, 8–192 kHz, up to eight channels and five minutes. **Start dictation** records from the system or selected microphone.
3. In an editor, press **Ctrl+Alt+Space** to start and press again to finish. On macOS Alt is Option. Click the shortcut on the home page or open **Shortcuts** in the sidebar to record a combination and choose between toggle and hold. Use Command on macOS or Ctrl elsewhere with 1–6 to switch sections, F to focus model or history search and comma for preferences. Cancel from the window or press Escape where the shortcut registered. Closing the window leaves the tray app running. Use Quit to exit.
4. On the dictation page, open **Recognition** or **Writing** to switch installed models and configured connections in place. **No rewriting** passes through the original transcript. To enable editing, add a writing model under **Connections**, then select it on the dictation page. Testing a connection sends a fixed sample and may incur a charge. Local dictation needs no account or paid key.

| Connection | Example base URL | Route added by Murmink |
| --- | --- | --- |
| OpenAI Chat Completions | https://api.openai.com/v1 | /chat/completions |
| Anthropic Messages | https://api.anthropic.com/v1 | /messages |
| OpenAI-compatible audio | https://api.openai.com/v1 | /audio/transcriptions |
| Self-hosted Chat Completions | http://127.0.0.1:11434/v1 | /chat/completions |

Enter a model ID provided by your server. Create separate connections to switch models. Each base URL must include its version prefix where applicable. HTTPS is required outside loopback. Redirects are disabled. The speech API receives the entire recording only when you select that source. A writing API receives the transcript and, when dictionary sharing is enabled, up to 80 deduplicated dictionary entries as spelling hints. Canceling a session invalidates pending insertion but cannot retract data already sent.

The home model menus support arrow keys, Enter and Escape. When a writing model is selected, even short greetings go through it. The transcript is visible during editing. A failed edit leaves your target app untouched and creates no history or usage entry, while keeping the raw transcript visible and copyable alongside **Retry edit**. A successful retry is preview-only. Click **Correct** on any result (or **Learn last correction** from the macOS menu bar after editing in an external app) to diff your fix and automatically add plausible misheard names and terms to the personal dictionary. Hover over result timings to inspect credential wait after recognition and request plus validation time.

## Rewrite prompt and themes

**Rewrite prompt** lets you edit or reset the single system prompt shared by all writing models. The transcript is sent separately. Settings are saved automatically. Text edits are saved after a short pause or when you leave the field. Changes made during dictation are queued until the session ends. The prompt and model ID are stored in SQLite. Keep keys out of prompts. Connection details and secrets are submitted together on **Add connection** or **Done**.

**Model library → Writing** detects an optional [Ollama server](https://docs.ollama.com/api/tags) on 127.0.0.1:11434. You can [download supported models](https://docs.ollama.com/api/pull) to that server and select a local model via the [Chat Completions adapter](https://docs.ollama.com/api/openai-compatibility). Ollama is installed separately. Use only a trusted local server and check the terms for each model.

Choose Mist, Tide or Night under **Preferences**. The palette takes effect immediately.

## Local history and credentials

Open **History** (Command/Ctrl + 6) and turn on **Keep history** to retain new microphone dictations. Choose 7 days, 30 days or keep forever. History includes the transcript, edited text, time and engine. It excludes audio, file imports, canceled sessions and unsuccessful recognition or editing. History is stored as local, unencrypted SQLite text in `history.db` under the app data directory. Expiration runs on startup, every hour while running, on history reads and writes, and when retention changes. Turning history off stops new entries. Clear existing entries explicitly or let them expire. Search, copy and delete are local.

API keys are stored separately from `settings.db` in a user-only (`0600`) `credentials.json` file under the app data directory, keyed by a hash of connection ID, protocol, and endpoint URL. Replacing or deleting a key updates both the file and the in-memory zeroizing cache, without triggering repeated macOS Keychain prompts across ad-hoc builds.

## Platform boundaries

- macOS uses a two-tier insertion strategy: Tier 1 writes directly via `AXSelectedText` on verified native controls with post-write verification (zero clipboard contact); Tier 2 falls back to clipboard-preserving synthetic `⌘V` (private `CGEventSource`, transient pasteboard marker, 900 ms safe restore) in browsers, Electron, chat apps, and terminals (stripping trailing newlines) when focus remains in the same non-password app. `AXSecureTextField` controls are refused. Without Accessibility permission or if you switched apps, copy from the preview.
- Windows uses the focused native Edit/RichEdit control, foreground window and caret location, with Unicode SendInput. Rich web editors, elevated apps and control-specific behavior still need validation.
- Linux uses preview and manual copy. X11 tries to register a global shortcut. On Wayland, start the app and bind a compositor shortcut to the absolute executable path with **--toggle**. Clipboard behavior depends on data-control or XWayland support.
- Sensitive field detection is best effort. Avoid dictating secrets. Audio is never persisted. Saving transcript history is optional and off by default. The last result remains visible until you clear it, replace it or quit. SQLite stores preferences, dictionary, endpoints and two local usage counters (today and all time). The Activity panel counts completed microphone dictations, excluding file imports, cancellations and empty results. Speed is final alphanumeric characters divided by recorded minutes, including pauses. Today follows local time. History and activity counters are independent. API secrets live in a separate user-only (`0600`) `credentials.json` file.

## Source map

| Path | Responsibility |
| --- | --- |
| [crates/voice](../crates/voice/src) | Session transitions, worker transport, HTTP protocols and rewrite checks |
| [desktop/src](../desktop/src) | Tauri commands, microphone, resampling, target checks, configuration, downloads, worker reuse |
| [native](../native) | Swift SpeechAnalyzer process and macOS accessibility bridge |
| [ui](../ui) | React preferences, recording indicator, preview, Chinese and English interface |
| [scripts](../scripts) | Cross-platform build, packaging, icons, and UI test runner |

The UI cannot read stored keys or invoke an arbitrary worker. Workers use length-prefixed 16 kHz mono PCM (plus optional UTF-8 dictionary context when advertised) on stdin and JSON lines on stdout. Real-time `earshot` VAD trims silence and dispatches completed speech segments while you speak. Sessions use one recognition engine throughout. A failed local request never uploads audio as a fallback. The model output checks are heuristics. Review consequential text.

## Downloading speech models

In **Speech → Search online**, search Hugging Face, ModelScope or both by model name. Try Qwen3-ASR or Whisper. Local filtering stays offline. A submitted search sends the keyword to the selected providers. Each search inspects up to eight promising public repositories from the first 40 results per provider. Expand a result to see the repository, format, file count and SHA-256 coverage. Sizes refer to the required files for that variant. Language labels use model descriptions or repository tags where available. A matching file layout cannot guarantee that a third-party conversion works.

Select **Installed** to filter app-managed speech downloads and see their combined file size. Switch away from a model before deleting it. The trash button asks for confirmation and permanently removes that local copy. Apple Speech, external folders and Ollama models remain under their respective owners' control.

Under **Speech → Add from link**, enter a public Hugging Face or ModelScope repository ID or URL, or an HTTPS link to a single-model ZIP, TAR.GZ, TGZ or TAR.BZ2 archive. Examples include [Qwen3-ASR 0.6B](https://huggingface.co/csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25) and [a multi-size repository](https://modelscope.cn/models/zengshuishui/Qwen3-ASR-onnx). Select a candidate and review the file count, size and SHA-256 coverage. The app checks repository file layout before downloading and checks archive contents after extraction. Use trusted sources and supply the publisher's digest for direct links. Both transfer size and extracted model data are limited to 6 GB.

The bottom bar tracks one active transfer across pages. Resume requires a known size, checksum and server support for Range requests. Otherwise the file starts over. Downloads are staged and checked before appearing in the library. They do not switch the active engine. Only the two supported sherpa-onnx layouts below can run. Public catalog endpoints use the main branch on Hugging Face and master on ModelScope. Text model management still uses Ollama or configured APIs.

## Models and license

Project code is [MIT licensed](../LICENSE). On Apple silicon macOS, Qwen3-ASR weights come from Hugging Face `mlx-community` ([Qwen3-ASR-1.7B-4bit](https://huggingface.co/mlx-community/Qwen3-ASR-1.7B-4bit) and [Qwen3-ASR-0.6B-8bit](https://huggingface.co/mlx-community/Qwen3-ASR-0.6B-8bit)). On other platforms, the 0.6B archive is distributed by [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models) and the 1.7B ONNX conversion comes from [thieunv-asilla on Hugging Face](https://huggingface.co/thieunv-asilla/sherpa-onnx-qwen3-asr-1.7B-int8/tree/69eb686fd94a4a865bb5340a3d6ac0d7f1fec0d5). See the original [0.6B](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) and [1.7B](https://huggingface.co/Qwen/Qwen3-ASR-1.7B) model cards for terms. Check notices before redistributing binaries or weights.

The app checks the pinned SHA-256 of each bundled catalog entry before extraction. For imported directories, use trusted model sources. Apple silicon Macs accept MLX Qwen3-ASR folders (`config.json` with `model_type: "qwen3_asr"`, `vocab.json`, `merges.txt`, and `.safetensors`). All platforms accept Qwen3-ASR ONNX (`conv_frontend.onnx`, `encoder.int8.onnx`, `decoder.int8.onnx`, and `tokenizer/`) and Whisper ONNX (matching `encoder`, `decoder`, and `tokens.txt`). Arbitrary GGUF or single ONNX files are unsupported.
