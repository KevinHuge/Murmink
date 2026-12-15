<p align="center">
  <a href="docs/assets/murmink.webp">
    <img src="docs/assets/murmink.webp" width="100%" alt="Murmink — a sound wave drawn in blue ink">
  </a>
</p>

<h1 align="center">Murmink</h1>

<p align="center">
  <strong>Open-source desktop dictation built around your own stack. Press once to speak, and keep the words you meant to send.</strong>
</p>

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
  &nbsp;&nbsp;/&nbsp;&nbsp;
  <a href="#highlights">Highlights</a> · <a href="#quick-start">Quick start</a> · <a href="docs/en.md">User guide</a> · <a href="LICENSE">MIT</a>
</p>

<br>

Murmink (from *murmur* and *ink*) turns natural speech into ready-to-send text: press a shortcut, speak, then press again. **Both speech recognition (ASR) and text editing (LLM) can run locally on your machine or connect to your own cloud APIs**, paired with a custom rewrite prompt and a personal dictionary that evolves from your corrections.

<p align="center">
  <a href="docs/screens/home-en.webp">
    <img src="docs/screens/home-en.webp" width="94%" alt="Murmink English dictation home screen">
  </a>
  <br>
  <sub>Switch speech and writing models right on the home screen · Mist, Tide, and Night palettes (click for full size)</sub>
</p>

| What you say | After optional editing |
| --- | --- |
| “Let's ship the beta on Tuesday, sorry, Thursday. And, um, keep the API unchanged.” | “Let's ship the beta on Thursday. Keep the API unchanged.” |
| “把那个，那个 pull request 发给 Alex，先别 merge。” | “把 pull request 发给 Alex，先别 merge。” |

<h2 id="highlights">Highlights</h2>

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Speech recognition (ASR) · Local GPU or cloud</strong><br><br>
      Defaults to <strong>Qwen3-ASR 1.7B</strong> (auto-downloaded on first launch if missing), with 0.6B and Apple Speech (macOS 26+) as lighter fallbacks. Runs natively on Apple Silicon GPUs via bundled MLX, auto-detects local GPUs on Windows/Linux with CPU fallback, or connects to any OpenAI-compatible Audio Transcriptions API—all switchable from the home screen.
    </td>
    <td width="50%" valign="top">
      <strong>Text editing (LLM) · Local, cloud, or off</strong><br><br>
      Stay fully offline with local Ollama models (such as Qwen 3), add multiple OpenAI-compatible or Anthropic Messages endpoints and switch anytime, or pick <strong>No rewriting</strong> to keep the verbatim transcript.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>Custom rewrite prompt</strong><br><br>
      All writing models share one open, editable <strong>Rewrite prompt</strong> (up to 6,000 characters, resettable anytime). Keep a casual voice, format crisp notes, or enforce bilingual spacing and punctuation—you write the rules, while transcripts are sent separately with no template variables.
    </td>
    <td width="50%" valign="top">
      <strong>Self-evolving personal dictionary (ASR + LLM)</strong><br><br>
      Your dictionary guides both stages: local ASR receives it directly as contextual hotwords so domain terms are heard right on the first pass, and optional LLM rewriting uses it as spelling hints. Fix any typo and click <strong>Correct</strong> (or <code>Learn last correction</code> in the macOS menu bar): Murmink aligns the diff, filters by phonetic closeness to ignore changes of mind, and grows your dictionary automatically.
    </td>
  </tr>
</table>

<p>
  <strong>Real-time VAD, two-tier insertion, and safe fallback</strong> — Built-in <code>earshot</code> streaming VAD resamples and trims silence as you speak, transcribing completed phrases in the background so stopping dictation only waits for the final tail. With Accessibility permission on macOS, Murmink prefers direct <code>AXSelectedText</code> insertion on native fields (zero clipboard contact) and falls back to clipboard-preserving <code>⌘V</code> (snapshot → transient paste → restore) in browsers, Electron, and chat apps while focus stays in the same non-password app. If editing fails, the raw transcript stays visible and copyable alongside <strong>Retry edit</strong>.
</p>

| Setup | Speech (ASR) | Writing (LLM) | Best for |
| --- | --- | --- | --- |
| Fully offline | Qwen3-ASR / Apple Speech | Local Ollama or No rewriting | Zero data leaving your device, no API cost |
| Local ASR + cloud LLM | Qwen3-ASR / Apple Speech | OpenAI-compatible / Anthropic API | Audio stays local; send text only for stronger editing |
| Cloud APIs | Remote transcription API | OpenAI-compatible / Anthropic API | Minimal local memory footprint using existing API credits |

<details>
<summary>More screens (rewrite prompt · transcript comparison · dark-mode history · shortcuts)</summary>
<br>
<table>
  <tr>
    <td width="50%" align="center">
      <a href="docs/screens/prompt.png"><img src="docs/screens/prompt.png" width="100%" alt="Custom rewrite prompt"></a><br>
      <sub>Custom rewrite prompt</sub>
    </td>
    <td width="50%" align="center">
      <a href="docs/screens/result.png"><img src="docs/screens/result.png" width="100%" alt="Transcript comparison"></a><br>
      <sub>Raw transcript vs. edited result</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <a href="docs/screens/history-night.png"><img src="docs/screens/history-night.png" width="100%" alt="Dark-mode history"></a><br>
      <sub>Local history in Night theme</sub>
    </td>
    <td width="50%" align="center">
      <a href="docs/screens/shortcuts.png"><img src="docs/screens/shortcuts.png" width="100%" alt="Shortcuts"></a><br>
      <sub>Shortcut recorder and conflict hints</sub>
    </td>
  </tr>
</table>
</details>

<h2 id="quick-start">Quick start</h2>

### Daily flow

1. **Ready out of the box.** Murmink defaults to **Qwen3-ASR 1.7B** and downloads it automatically if not yet installed; switch models, enable local Ollama, or add cloud APIs anytime from **Model library**, **Connections**, or the home screen.
2. **Dictate anywhere.** Press <kbd>Ctrl</kbd> + <kbd>Option</kbd> + <kbd>Space</kbd> on macOS (<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> on Windows and Linux X11) to start and press again to stop, or switch to hold-to-talk under **Shortcuts**.
3. **Transcribe as you speak, insert and refine.** Real-time VAD trims silence and transcribes finished phrases while you are still talking, then inserts at your cursor once you stop. Compare raw and edited versions in place, or click **Correct** to feed misheard terms into your dictionary.

### Platforms and build

| Platform | Status |
| --- | --- |
| macOS 14+ · Apple silicon | Self-contained DMG and source builds with native MLX GPU acceleration; two-tier insertion (direct AX + clipboard-preserving paste) with Accessibility permission |
| macOS 14+ · Intel | Cross-compiled DMG and source builds |
| Windows x64 | Experimental; auto-detects local GPU (CUDA / DirectML) with CPU fallback; insertion currently targets native Edit and RichEdit controls |
| Linux x64 | Experimental; auto-detects NVIDIA GPU with CPU fallback; preview and manual copy, with a compositor shortcut needed on Wayland |

Building from source requires stable Rust, Node.js 24, and pnpm 11 (on Apple silicon macOS, also run `brew install mlx-c` to bundle the GPU backend; macOS requires Swift 6.2 and the macOS 26 SDK to build the Apple Speech adapter while running on macOS 14+):

```bash
pnpm install --frozen-lockfile
pnpm desktop --release
```

On macOS, open `target/release/Murmink.app`. On Windows or Linux, run `target/release/voice-input` (with `.exe` on Windows) alongside `voice-asr`. See the [user guide](docs/en.md) for full setup and usage details.

## Privacy and storage

- **No saved recordings.** Microphone audio stays in memory during resampling and recognition and is never written to disk.
- **No silent cloud fallback.** Offline recognition needs no account or API key, and local failures never upload audio; data only leaves your device when you explicitly select a remote endpoint.
- **Separate history and secrets.** Text history is off by default and stored locally in `history.db` when enabled (with 7-day or 30-day auto-expiry). API keys live in a dedicated user-only (`0600`) local `credentials.json` file outside settings, avoiding repeated Keychain prompts on ad-hoc builds.

## Project structure

```text
murmink/
├── crates/voice/     # Session state machine, MLX GPU & ONNX workers, HTTP writing, checks & learning
├── desktop/          # Tauri backend: streaming mic + earshot VAD, model pool, history, usage & vault
├── native/           # macOS Swift SpeechAnalyzer worker and two-tier insertion bridge
├── ui/               # React + TypeScript desktop UI, bilingual copy, and themes
├── scripts/          # Cross-platform build, packaging, icon generation & UI test runner
├── packaging/        # Windows NSIS, Linux desktop entry, and release notes
├── docs/             # Bilingual user guides
└── tests/            # macOS WKWebView simulated interaction suite
```

## License

Project code is licensed under [MIT](LICENSE). Speech and language model weights are downloaded separately and remain subject to [their own terms](docs/en.md#models-and-license).
