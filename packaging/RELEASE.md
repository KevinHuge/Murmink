## Murmink · 开发预览 / Developer preview

| Platform | Download | Install |
| --- | --- | --- |
| macOS 14+ · Apple Silicon | `macos-arm64.dmg` | 将 Murmink 拖入「应用程序」 / Drag Murmink to Applications |
| macOS 14+ · Intel | `macos-x86_64.dmg` | 同上 / Same steps, cross-compiled build |
| Windows x64 | `windows-x64-setup.exe` | 需要 WebView2 / Requires WebView2 |
| Ubuntu 24.04 amd64 | `linux-amd64.deb` | 用系统软件安装器打开 / Open in the system package installer |

退出旧版后再替换。安装包不含模型和个人数据。Apple Speech 需要 macOS 26 及对应语言资源。可在模型库下载 Qwen3-ASR。使用第三方改写服务可能产生费用。历史记录默认关闭，开启后以明文存储在本机。

Quit the older app before updating. Models are downloaded separately. Apple Speech needs macOS 26 and installed language assets. Third-party API providers may charge for usage. History is opt-in and stored locally as plaintext.

macOS 使用本地临时签名，未经公证。Windows 安装包未签名。系统可能拦截安装。Windows 的自动输入限部分原生文本框，Linux 目前支持预览和复制。

Mac builds are ad-hoc signed and not notarized. Windows packages are unsigned. The OS may block installation. Windows insertion is limited to supported native controls. Linux supports preview and copy.
