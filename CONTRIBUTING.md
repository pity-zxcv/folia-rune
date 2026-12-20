简体中文 | [English](docs/CONTRIBUTING.en.md)

# 贡献指南

感谢每一位为 Folia Rune 贡献代码、文档、问题报告与反馈的人。

本文是本仓库当前的代码贡献规范。**必须**、**禁止**为硬性要求；**应当**、**不应**为默认要求，例外须在 PR 中说明理由；**可以**为建议。

## 原则

- Folia Rune 是 [chthollyphile/folia-major](https://github.com/chthollyphile/folia-major) 的非官方 Rust + Rune 移植，并基于 [Techuouo520/Folia-rust](https://github.com/Techuouo520/Folia-rust)。移植的界面与动画**应当**保持原版的布局、字号、配色、时长与缓动，除非差异是有意为之并已记录。
- 新增、删除功能，以及架构调整、新增依赖，**应当**先开 Issue 确认方向。小型修复和文档纠错可以直接提交 PR。
- 一个 PR 只处理一个主题，**禁止**夹带无关的重构与格式化。

## 开发环境

- 工具链由 `rust-toolchain.toml` 固定，**禁止**在普通功能 PR 中修改。Windows 使用 MSVC 工具链。
- 构建 workspace：`cargo build --workspace`。
- 运行应用：`cargo run -p folia-app-rune`；因为 `crates/folia-app-rune` 是 default member，也可以直接 `cargo run`。
- 发布构建：`cargo build --release`。Windows 生成物是 `target/release/folia-rune.exe`。
- 旧的 iced 应用与独立 `test/` workspace 已删除；不要把它们作为构建或测试说明恢复。

## 架构

workspace 内依赖方向应当保持单向，下层**禁止**依赖上层。主要层次如下：

| crate | 职责 |
|---|---|
| `folia-app-rune` | 程序入口、应用状态与宿主集成 |
| `folia-shell-rune` | 窗口、托盘、平台 Shell 与调试宿主 |
| `folia-ui-rune` | Rune 页面、控件与交互状态 |
| `folia-visualizer-rune` | Rune 可视化场景桥接 |
| `folia-visualizer` / `folia-render` | 歌词动画样式、wgpu 渲染与帧调度 |
| `folia-text-rune` / `folia-render-text` | 文本整形、字形与歌词渲染基础 |
| `folia-player` | 解码、输出、队列、音量、均衡器 |
| `folia-lyrics` | 歌词解析、逐字时序、断行 |
| `folia-omni` | 在线平台统一入口与 `Provider` trait |
| `folia-library` | 本地音乐、歌单、SQLite 索引 |
| `folia-store` | 设置、持久化、凭据 |
| `folia-i18n` | 语言包 |
| `folia-core` | 核心数据模型，不依赖其他 folia crate |

- 在线功能**必须**经 `folia-omni` 的门面接口；平台原始接口与加密算法只能出现在对应平台实现中。omni 缺能力时先补 trait 与门面，**禁止**绕过。
- `vendor/rune` 与 `vendor/librespot-core` 是有意保留的 vendored/patched 依赖。新增分叉或补丁**必须**有明确理由、固定来源、保留许可证，并在 `NOTICE` 与相应 vendored 文档中记录。
- 模块之间只用对方的公开接口。同一逻辑只写一份，放在拥有该概念的最底层 crate。

## 代码质量

所有贡献者与维护者**应当**按以下顺序权衡代码质量，从最重要到次要：

1. **健壮性**：异常输入、网络失败、文件缺失等情况都能正确处理，不崩溃、不丢数据。
2. **可读性**：命名准确、结构清晰，他人不需要作者解释也能读懂。
3. **可维护性**：修改一处不牵连无关模块，问题容易定位和修复。
4. **高效性**：没有多余的计算、内存分配与重绘。
5. **可复用性**：同一逻辑只实现一次，供各处调用。
6. **可扩展性**：新增同类功能（如样式、平台）时只需添加代码，不改动已有实现。

### 格式与 Lint

- 文本文件**必须**使用 LF 换行，Rust 代码**必须**用 rustfmt 格式化。
- workspace 已禁止 `unsafe_code`、`unwrap_used`、`expect_used`、`panic`、`dbg_macro`、`print_stdout`、`print_stderr`，**禁止**放宽；**不应**用 `#[allow]` 绕过。
- 当前仓库仍有一些历史警告；PR **不应**引入新的警告。能安全清理相关警告时**可以**顺手清理，但不要夹带大规模无关修复。

### 命名与结构

- 模块与文件 `snake_case`，类型 `UpperCamelCase`，常量 `SCREAMING_SNAKE_CASE`；样式与平台目录沿用原版 id。
- **禁止**使用 `utils`、`helpers`、`common`、`manager` 等含糊的模块名。
- **禁止**为未来预留参数、配置、trait、泛型与抽象层；trait 至少有两个实现才引入。
- **禁止**提交注释掉的代码、`TODO` 与空实现。

### 错误处理、线程与渲染

- 错误**必须**传递或记录，**禁止**静默吞掉。库 crate 通常用 `thiserror`；应用层可以用 `anyhow`。
- `unsafe` 只允许出现在 FFI 绑定与必要的 GPU、音频、平台互操作处，每一处**必须**附一行 `// SAFETY:` 说明。
- UI 线程与渲染线程**禁止**做网络、磁盘 IO 与解码。音频回调线程**禁止**分配内存、加锁、打日志。
- 没有动画时**必须**停止帧循环。每帧**禁止**重建管线与绑定组。着色器只用 WGSL。
- 日志只用 `tracing`，保留错误链。

### 界面、国际化与持久化

- 图标只用 lucide。
- 界面文字**必须**走 `folia-i18n`；新增键**必须**同步加到所有受支持的语言包。繁体中文由构建生成，**禁止**手写。
- 已发布的设置键名**禁止**改名；结构变更**必须**递增 schema 版本并提供迁移。
- 凭据**必须**只存系统密钥库，**禁止**出现在设置文件、日志、界面、Issue、PR 或截图中。

## 注释规范

- 每个功能、每个独立模块（文件）**必须**有注释，说明它的用途与职责。函数内部的注释按需添加。
- 注释**必须**简洁明了，写“为什么”，**禁止**复述代码。照原版移植的常数与公式**应当**注明原版出处。
- 语言**应当**用英文，可以用简体中文；同一文件**应当**统一。

## AI 辅助开发

本项目允许使用 AI 编程。无论代码由谁编写，提交者都对全部内容负责，**必须**能解释每一处改动，并确保代码的健壮性。

- 提交前**必须**亲自审查完整 diff，并实际运行验证功能。
- PR 中**应当**注明使用的主要工具与模型。
- 未经人工审查、由自动化系统直接发起的 PR 一律关闭。

## 提交信息

- **必须**用英文。标题不超过 50 个字符，祈使句，首字母大写，不加句号。
- 正文写改了哪个模块、接口、数据格式或算法，**禁止** `fix bug`、`update code` 之类的空泛描述。
- 提交**应当**签名。

## 提交前检查

至少运行：

```bash
cargo fmt --all --check
cargo check --workspace
cargo test --workspace
cargo build --release
```

- 每次推送与 PR 都会由 CI 在 Windows 上运行 `cargo check --locked --workspace` 和 `cargo test --locked --workspace`。
- 界面改动**应当**附截图；移植的界面最好与原版同一位置对比。
- 性能相关的改动**应当**附 release 构建下的测量数据。

## Issue 与 PR

- Issue 写明版本、系统、复现步骤、预期与实际行为；移植部分的视觉问题附原版对比截图。
- PR 描述写明：解决的问题、方案与取舍、与原版的差异、验证方式与结果、未验证的部分。
- **禁止**在 Issue、PR、日志或截图中公开账号、Cookie、Token、API Key。

## 许可证

Folia Rune 移植自 [folia-major](https://github.com/chthollyphile/folia-major)，以 [AGPL-3.0-only](LICENSE) 发布。提交贡献即同意以 AGPL-3.0-only 授权你的贡献。
