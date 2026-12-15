## Murmink v0.2.0

| Platform | Download | Install |
| --- | --- | --- |
| macOS 14+ · Apple Silicon | `macos-arm64.dmg` | 将 Murmink 拖入「应用程序」 / Drag Murmink to Applications |
| macOS 14+ · Intel | `macos-x86_64.dmg` | 同上 / Same steps, cross-compiled build |
| Windows x64 | `windows-x64-setup.exe` | 需要 WebView2 / Requires WebView2 |
| Ubuntu 24.04 amd64 | `linux-amd64.deb` | 用系统软件安装器打开 / Open in the system package installer |

### 主要更新 / What's new
- **Apple Silicon 原生 MLX GPU 加速**：内置自包含 MLX 推理后端（免配 Python），1.7B 识别提速约 6–7×；Windows / Linux 自动检测本地 GPU（CUDA / DirectML）并安全回退 CPU。
- **实时 `earshot` VAD 边说边转**：说话过程中流式重采样并自动裁剪静音，说完一句即在后台识别，停录后只需等待尾句。
- **个人词典直通 ASR + LLM**：本机识别阶段直接将个人词典作为热词上下文送入 ASR，结合纠错自生长闭环持续提升专有名词命中率。
- **默认 Qwen3-ASR 1.7B**：首次启动缺失时自动下载，Apple Speech 保留为 macOS 系统备选；API 密钥改为本机 `0600` 凭据文件存储，不再反复弹出钥匙串密码框；强化 macOS 两级写回并修复 HUD 主线程问题。

退出旧版后再替换。安装包不含模型和个人数据。macOS 使用本地临时签名，替换后若自动粘贴失效，请在「系统设置 → 隐私与安全性 → 辅助功能」重新添加 Murmink。历史记录默认关闭，开启后以明文存储在本机。

Quit the older app before updating. Models are downloaded separately. Mac builds are ad-hoc signed and not notarized; re-add Murmink in System Settings → Privacy & Security → Accessibility if direct paste stops after updating. Windows packages are unsigned. History is opt-in and stored locally as plaintext.
