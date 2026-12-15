<p align="center">
  <a href="docs/assets/murmink.webp">
    <img src="docs/assets/murmink.webp" width="100%" alt="Murmink · 蓝色墨迹汇成的声波">
  </a>
</p>

<h1 align="center">Murmink</h1>

<p align="center">
  <strong>自由选模型的开源桌面语音输入工具。按一下开口，留下的就是你想发出去的文字。</strong>
</p>

<p align="center">
  <strong>简体中文</strong> · <a href="README.md">English</a>
  &nbsp;&nbsp;/&nbsp;&nbsp;
  <a href="#核心特性">核心特性</a> · <a href="#开始使用">开始使用</a> · <a href="docs/zh-CN.md">使用指南</a> · <a href="LICENSE">MIT</a>
</p>

<br>

Murmink（取自 *murmur* 与 *ink*）让口述直接成为顺手的文字：按下快捷键说话，再按一次结束。**语音识别（ASR）和文字整理（LLM）都可以自由选择本机运行或接入云端 API**，搭配可自定义的改写提示词与会随纠错持续演进的个人词典，按你自己的表达习惯输出文字。

<p align="center">
  <a href="docs/screens/home-zh.webp">
    <img src="docs/screens/home-zh.webp" width="94%" alt="Murmink 中文听写首页">
  </a>
  <br>
  <sub>首页可直接切换语音识别与文字整理模型，内置雾蓝、潮汐与夜航三套配色（点击查看大图）</sub>
</p>

| 你说的话 | 开启文字整理后 |
| --- | --- |
| “那个，周二下午开会，哎不对，周三下午三点，地点不变。” | “周三下午三点开会，地点不变。” |
| “把那个，那个 pull request 发给 Alex，先别 merge。” | “把 pull request 发给 Alex，先别 merge。” |

<h2 id="核心特性">核心特性</h2>

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>语音识别（ASR）· 本机 GPU 与云端自由切换</strong><br><br>
      默认采用 <strong>Qwen3-ASR 1.7B</strong>（首次启动若本地缺失自动下载），同时提供 0.6B 与 macOS 26+ Apple Speech 作为备选。Apple 芯片 Mac 内置 MLX GPU 原生加速（免配 Python），Windows / Linux 自动检测本地 GPU 并在无独显时回退 CPU；也支持在线检索导入兼容模型或接入任意 OpenAI 兼容云端转写 API，首页一键切换。
    </td>
    <td width="50%" valign="top">
      <strong>文字整理（LLM）· 本地、云端或不改写</strong><br><br>
      想要完全离线，可直接选用本机运行的 Ollama（如 Qwen 3）；追求更强润色，可配置任意 OpenAI 兼容或 Anthropic Messages 接口并保存多条连接随时切换；只需逐字转写时，选「不改写」直接输出原文。
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong>自定义改写提示词</strong><br><br>
      所有文字模型共用一份开放编辑的「改写提示词」（支持最多 6000 字符，随时恢复默认）。保留口语感、整理成会议纪要，或约定中英空格与标点习惯，规则由你自己定义，原文单独发送，无需手工拼模板变量。
    </td>
    <td width="50%" valign="top">
      <strong>会长期演进的个人词典（直通 ASR + LLM）</strong><br><br>
      词表同时作用于两个阶段：本机识别时直接作为热词上下文送入 ASR，从听写第一步就提高专有名词命中率；开启文字整理时再作为拼写先验辅助校对。修改错字后点「纠错学习」（或 macOS 菜单栏 <code>Learn last correction</code>），通过拼音与辅音近音过滤自动把专有名词记入词典，忽略普通改口。
    </td>
  </tr>
</table>

<p>
  <strong>实时 VAD 边说边转、两级写回与失败保底</strong> — 内置 <code>earshot</code> 纯 Rust 实时 VAD，在说话过程中流式重采样并自动裁剪静音，说完一句即在后台识别，停录后只需等待最后一点尾句。macOS 授予辅助功能后，优先通过原生 Accessibility 直写输入框（不触碰剪贴板）；面对浏览器、Electron、聊天软件等不支持直写的应用，在不切走窗口且非密码框的前提下，自动降级为「快照原剪贴板 → 瞬时粘贴 → 恢复原剪贴板」。改写失败时保留原文可随时复制，点「重新整理」直接复用已有转写，无需重录。
</p>

| 组合方式 | 语音识别（ASR） | 文字整理（LLM） | 适合场景 |
| --- | --- | --- | --- |
| 全本机离线 | Qwen3-ASR / Apple Speech | 本机 Ollama 或「不改写」 | 零数据离机、无网络或无 API 费用 |
| 本机识别 + 云端整理 | Qwen3-ASR / Apple Speech | OpenAI 兼容 / Anthropic API | 录音留在本地，只发文本换取更佳润色 |
| 全云端 API | 远程转写 API | OpenAI 兼容 / Anthropic API | 轻量占用本机内存，复用已有云端额度 |

<details>
<summary>查看更多界面（改写提示词 · 原文对照 · 深色历史记录 · 快捷键）</summary>
<br>
<table>
  <tr>
    <td width="50%" align="center">
      <a href="docs/screens/prompt.png"><img src="docs/screens/prompt.png" width="100%" alt="改写提示词"></a><br>
      <sub>自定义改写提示词</sub>
    </td>
    <td width="50%" align="center">
      <a href="docs/screens/result.png"><img src="docs/screens/result.png" width="100%" alt="原文与整理结果对照"></a><br>
      <sub>原始转写与整理结果对照</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <a href="docs/screens/history-night.png"><img src="docs/screens/history-night.png" width="100%" alt="深色模式历史记录"></a><br>
      <sub>夜航模式下的本地历史记录</sub>
    </td>
    <td width="50%" align="center">
      <a href="docs/screens/shortcuts.png"><img src="docs/screens/shortcuts.png" width="100%" alt="快捷键录入"></a><br>
      <sub>快捷键录入与冲突提示</sub>
    </td>
  </tr>
</table>
</details>

<h2 id="开始使用">开始使用</h2>

### 日常流程

1. **开箱即用**：默认选中 **Qwen3-ASR 1.7B**，本地未下载时自动拉取；也可在「模型库」切换 0.6B / Apple Speech / 本机 Ollama，或在「API 连接」添加云端接口，之后在首页随时切换。
2. **随时开口**：在编辑器中按 <kbd>Ctrl</kbd> + <kbd>Option</kbd> + <kbd>Space</kbd> 开始，再按一次结束（Windows / Linux X11 为 <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd>）；可在「快捷键」修改组合键或切为按住说话。
3. **边说边转、写回与纠错**：实时 VAD 自动去静音并分段后台识别，停录后迅速写回当前光标位置。可在结果区对照原文，或点击「纠错学习」持续丰富个人词典。

### 平台支持与构建

| 平台 | 当前状态 |
| --- | --- |
| macOS 14+ · Apple 芯片 | 自包含 DMG 与源码构建，内置 MLX GPU 原生加速；允许辅助功能后支持原生 AX + 无痕剪贴板两级写回 |
| macOS 14+ · Intel | 支持交叉编译 DMG 与源码构建 |
| Windows x64 | 实验性支持；自动检测本地 GPU（CUDA / DirectML）并安全回退 CPU；自动写入目前限原生 Edit / RichEdit 控件 |
| Linux x64 | 实验性支持；自动检测 NVIDIA GPU 并安全回退 CPU；支持预览与手动复制，Wayland 需自行绑定系统快捷键 |

从源码构建需要稳定版 Rust、Node.js 24 与 pnpm 11（Apple 芯片 macOS 另需 `brew install mlx-c` 以打包 GPU 推理后端；macOS 编译 Apple Speech 适配器另需 Swift 6.2 与 macOS 26 SDK，产物可在 macOS 14+ 运行）：

```bash
pnpm install --frozen-lockfile
pnpm desktop --release
```

macOS 打开 `target/release/Murmink.app`；Windows 与 Linux 运行 `target/release/voice-input`（Windows 带 `.exe`），并将 `voice-asr` 保留在同一目录。详细配置与用法见 [使用指南](docs/zh-CN.md)。

## 隐私与存储

- **录音不落盘**：麦克风音频仅在内存中完成重采样与识别，从不写入磁盘。
- **不静默上云**：离线识别不需要账号或 API 密钥，本地失败不会自动切到云端；只有主动选择云端接口时数据才会发往对应服务端。
- **历史与凭据隔离**：文字历史默认关闭，开启后以本地 SQLite 存放在 `history.db`（支持 7 天 / 30 天自动清理）；API 密钥单独保存在仅当前用户可读（`0600`）的本地凭据文件 `credentials.json` 中，不触发钥匙串反复弹窗。

## 项目结构

```text
murmink/
├── crates/voice/     # 会话状态机、MLX GPU / ONNX 离线识别引擎、HTTP 改写校验与词典学习
├── desktop/          # Tauri 后端：流式麦克风 + earshot VAD、模型池、历史、统计与凭据库
├── native/           # macOS Swift SpeechAnalyzer 适配器与两级写入桥接
├── ui/               # React + TypeScript 桌面界面、双语与三套主题
├── scripts/          # 跨平台构建、打包校验、图标生成与界面测试脚本
├── packaging/        # Windows NSIS、Linux Desktop 文件与发布说明
├── docs/             # 中英文使用指南
└── tests/            # macOS WKWebView 模拟交互测试
```

## 许可

项目代码采用 [MIT 许可](LICENSE)。语音与语言模型权重单独下载，适用各自的许可条款，详情见 [使用指南](docs/zh-CN.md#模型格式与许可)。
