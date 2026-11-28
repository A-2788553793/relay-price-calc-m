# 项目说明与开发文档

本文档说明当前源码中的交互与计算规则、模块结构、存储与平台适配细节，以及本地测试和打包方法。

## 1. 交互与输入规则

- **双模型面板**：每组包含自定义名称（最多 30 个字符，留空回退为 `模型1` / `模型2`）及 5 个字段：`输入`、`输出`、`缓存写入`、`缓存读取`、`平均缓存率（%）`。
- **空白与零值**：全空显示 `—`。已填写但缺项时仍暂按 `0` 显示系数，不给出名次、赢家或节省比例。正式比较要求两组均填写缓存率和有非零权重的单价：`0%` 只要求输入、输出；`100%` 只要求缓存写入、读取；其余缓存率要求四个单价。免费请显式填 `0`。
- **字符解析**：自动裁剪首尾空白，兼容全角数字（`０–９`）、句点（`．`、`。`）与科学计数法。仅缓存率允许单个末尾 `%` 或 `％`；裸百分号、重复百分号和单价栏百分号不再作为有效数值。旧配置中的原始文本照常加载，若已不符合格式则标红待修正。
- **错误隔离**：负数、非数字或缓存率 `> 100%` 时在对应字段标红；各字段合法但计算溢出时，在模型卡和摘要说明，不阻塞另一组计算。
- **清空保护**：全部清空需确认，保留名称、主题和字号，且不可撤销。单组清空可在本次使用中撤销；重新编辑该组价格后，撤销失效。恢复的价格立即保存；退出后不保留撤销快照。
- **纵向滚动**：主表单、设置和关于页共用 Slint 原生拖动，松手后的惯性从 250 ms 调至 350 ms，触边时仍限位。不显示滚动条，直接在内容区上下滑动；次级页面打开时隐藏主表单，关闭后保留主表单的滚动位置。

- **Android 高刷新率**：Android 11 及以上在窗口创建或重新获得焦点时，向系统请求当前分辨率下设备支持的最高刷新率（仅在高于 60 Hz 时）。只请求可无缝切换的模式；不修改系统设置，也不保证系统采纳。高刷接口从公开 NDK 库 `libnativewindow.so` 按需加载，旧系统或调用失败时沿用系统默认；动画时长和绘制调度不变。Android 关于页可查看上次请求及接口返回码、当前模式和系统向应用报告的刷新率；「重新读取」只读，不会重新发出请求。诊断值不是应用渲染帧率。仅用于本地对照的 `android-refresh-120-test` 构建请求当前分辨率最接近 120 Hz 的模式（偏差最多 0.5 Hz）；没有匹配模式则不请求，不影响默认构建。

- **窗口级对照**：仅本地 `android-refresh-window-120-test` 构建使用公开窗口属性 `preferredRefreshRate`，在 Android 主线程请求同分辨率的 120 Hz 模式；不同时发送原生绘图表面的高刷请求，也不改系统的应用刷新率选项。若两个测试特性同时启用，以窗口级请求为准。

## 2. 计价与排名逻辑

设缓存命中率 `r = 缓存率 / 100`：

```text
价格系数 = (输入 + 输出) × (1 − r) + (缓存读取 + 缓存写入) × r
节省比例(%) = (较贵系数 − 最低系数) / 较贵系数 × 100
```

- **容差判等**：采用 `RELATIVE_EPSILON = 1e-12`，满足 `|a − b| <= max(|a|, |b|) × 1e-12` 视为同价并列；排序时以每组最小值为锚点归并，避免近似相等传递。
- **展示精度**：价格系数默认最多保留 4 位小数，非零且绝对值 `< 1e-4` 或 `≥ 1e15` 时使用科学计数法。有实际胜负但显示相同时，两组系数自动增加显示精度；落在比较容差内的不同数值则说明为并列。节省比例保留 1 位小数，存在真实价差但 `< 0.05%` 时显示「不到0.1%」。

## 3. 代码结构

| 路径 | 职责 |
| :--- | :--- |
| `src/calc.rs` | 纯计价公式、容差比较、分组排序、数字解析与格式化 |
| `src/model.rs` | 无 UI 双模型表单状态、字段校验、排名与结论生成 |
| `src/storage.rs` | `config.json` 序列化、原子写入、旧配置兼容与坏文件备份 |
| `src/app.rs` | Slint 界面状态同步、事件绑定与即时保存触发 |
| `src/android.rs` / `src/lib.rs` | Android `NativeActivity` 入口与浏览器 Intent 调用 |
| `ui/app.slint` | 主界面、模型卡片、浅/深主题及设置/关于页定义 |
| `scripts/` | 字体覆盖检查（`check-font.py`）、Linux 打包（`build-android.sh`）与 APK 校验（`verify-apk.py`） |
| `tests/` | 核心公式（`core.rs`）、持久化（`storage.rs`）及 UI/IME 联调测试（`ui.rs`、`ui_storage.rs`） |

- **Cargo 特性**：默认无图形依赖，仅编译核心与存储层；启用 `--features ui` 后在桌面端使用软件渲染器，在 Android 端启用 `backend-android-activity-06`（Skia）。

## 4. 存储与 Android 适配

- **原子持久化**：Android 端保存在内部私有目录 `config.json`（`version = 1`，仅存原始输入字符串、主题与字号）。写入时通过 `0o600` 临时文件 + `sync_all` + `rename` 原子替换；兼容截取旧版 4 模型配置前两组；遇到损坏文件先备份为 `config.broken-*.json`，遇到未知版本号或超 `1 MiB` 文件则进入只读保护。
- **内嵌中文字体**：编译期静态嵌入 `assets/fonts/NotoSansCJKsc-Regular.otf`（v2.004），避免不同 Android ROM 缺字。
- **输入法小数点兼容**：绕开 Slint 1.14 Android `CommitComposition` 在 `decimal` 模式下误拒小数点后数字的问题，Android 端输入框切换为 `InputType.text`，由 Rust 模型层统一做数值校验。
- **16 KB 页对齐**：原生库链接开启 `max-page-size=16384`，配合 `zipalign -P 16` 与 `verify-apk.py` 静态核验 `PT_LOAD` 段对齐。

## 5. 本地测试与构建

```bash
# 字体覆盖、脚本语法与校验器自测
python3 scripts/check-font.py
bash -n scripts/build-android.sh
python3 scripts/test_verify_apk.py

# 格式、测试与严格 Clippy（Rust 1.90.0）
cargo fmt --all -- --check
cargo test --locked --features ui
cargo clippy --locked --all-targets --features ui -- -D warnings

# 桌面端预览（内存存储，不写盘）
cargo run --locked --features ui
```

**Android 打包（Linux x86_64）**：配置 JDK 17、Android SDK（`platforms;android-34`、`build-tools;35.0.0`）、NDK `28.2.13676358` 及 `cargo-apk 0.10.0` 后运行 `bash scripts/build-android.sh`，测试签名 APK 与校验信息输出至 `dist/`。
