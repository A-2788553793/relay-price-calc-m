# 项目说明与开发文档

本文档说明 `relay-price-calc-m`（`v0.2.7`）的交互与计算规则、模块结构、存储与 Android 平台适配细节，以及本地测试和打包方法。

## 1. 交互与输入规则

- **双模型面板**：每组包含自定义名称（最多 30 个字符，留空回退为 `模型1` / `模型2`）及 5 个字段：`输入`、`输出`、`缓存写入`、`缓存读取`、`平均缓存率（%）`。
- **暂估与正式比较**：5 个字段全空显示 `—`。已填写部分字段但缺项时暂按 `0` 预览价格系数，不给出名次、赢家或节省比例。正式比较要求两组均填写缓存率及非零权重单价（`0%` 仅需输入、输出；`100%` 仅需缓存写入、读取；其余缓存率需填齐四项单价；免费项请显式填 `0`）。
- **字符解析**：自动裁剪首尾空白，兼容全角数字（`０–９`）、句点（`．`、`。`）与科学计数法。仅缓存率允许单个末尾 `%` 或 `％`；裸百分号、重复百分号和单价栏百分号均判为格式错误。旧配置中的原始文本照常加载，不合格式时标红待修正。
- **错误隔离**：负数、非数字或缓存率 `> 100%` 时在对应字段标红；单字段合法但加权计算溢出时，在模型卡与结论区提示「数值过大，无法计算」，不阻塞另一组计算。
- **清空保护**：全部清空需弹窗确认（支持 `Escape` 取消），仅清价格并保留名称、主题和字号，确认后不可撤销。单组清空提供独立的「撤销清空」按钮，在本次会话内可恢复，再次编辑该组价格后撤销自动失效。
- **触屏纵向滚动**：主表单、设置和关于页统一使用无滚动条的 `VerticalScroll`（基于原生 `Flickable`，移除右侧滚动条触控拦截）。松手惯性参照 Android `VelocityTracker` / `OverScroller`：以松手前 100 ms 内触点的最小二乘速度为初速（手指停住超过 40 ms 再松手则不滑行），滑行距离和时长按 Android 样条模型随速度增长（慢拖约 0.1–0.2 s 轻停，快甩可滑行 1 s 以上），减速曲线 `CubicBezier([0.175, 0.5, 0.35, 1.0])` 起始斜率与手指速度一致、尾段平滑收敛至零，撞到边缘时按同一初速提前缓停；贝塞尔参数求解精度提升至误差上限 `1e-5`；打开设置或关于页时隐藏主表单以保留原滚动位置。
- **失焦收起编辑**：在主表单点击空白区域或开始上下拖动（含已停在顶/底边缘时的拖动），当前输入框立即失焦，隐藏闪烁光标与 Android 水滴手柄并收起软键盘；直接点击输入框或按钮仍正常响应。
- **软键盘避让**：输入框获得焦点或软键盘弹出导致可见区域变矮时，主表单自动滚动最短距离，使当前输入框上下各留 `16px` 完整露出在键盘上方（程序滚动不触发失焦，光标水滴手柄随输入框同步移动），避免被遮挡的输入框在按键时被 Slint 判定为不可见而丢失焦点、收起键盘。
- **焦点框**：按钮与开关行的蓝色焦点框仅在键盘 Tab 导航时显示，触屏点击不显示；按钮被禁用（如「清空本组」清空后）时焦点框立即隐藏。

## 2. 计价与排名逻辑

设缓存命中率 `r = 缓存率 / 100`：

```text
价格系数 = (输入 + 输出) × (1 − r) + (缓存读取 + 缓存写入) × r
节省比例(%) = (较贵系数 − 最低系数) / 较贵系数 × 100
```

- **容差判等**：采用 `RELATIVE_EPSILON = 1e-12`，满足 `|a − b| <= max(|a|, |b|) × 1e-12` 视为同价并列；排序时以每组最小值为锚点归并，避免近似相等传递。非完全相等但落在容差内时，结论提示「差值在比较容差内，视为并列」。
- **展示精度**：价格系数默认最多保留 4 位小数，非零且绝对值 `< 1e-4` 或 `≥ 1e15` 时使用科学计数法。存在真实胜负但两组在 4 位小数下显示相同时，自动提升至 `5–8` 位小数（仍相同则转科学计数法）。节省比例保留 1 位小数，存在真实价差但 `< 0.05%` 时显示「不到0.1%」。

## 3. 代码结构

| 路径 | 职责 |
| :--- | :--- |
| `src/calc.rs` | 纯计价公式、容差比较、分组排序、数字解析与自适应精度格式化 |
| `src/model.rs` | 无 UI 双模型表单状态、暂估/正式比较判定、字段校验与结论生成 |
| `src/storage.rs` | `config.json` 序列化、原子写入、旧配置兼容与坏文件备份 |
| `src/app.rs` | Slint 界面状态同步、单组清空撤销状态机、事件绑定与即时保存触发 |
| `src/refresh_rate.rs` | Android 同分辨率高刷新率档位优选策略（优先 120 Hz） |
| `src/android.rs` / `src/lib.rs` | Android `NativeActivity` 入口、主线程窗口高刷请求与浏览器 Intent |
| `ui/app.slint` | 主界面、无滑条 `VerticalScroll`、清空确认弹窗、主题缩放及设置/关于页 |
| `vendor/` | 通过 `[patch.crates-io]` 锁定的 `i-slint-core` 与 `i-slint-backend-android-activity` 1.14.1 补丁副本 |
| `scripts/` | 字体覆盖检查（`check-font.py`、`font_common.py`）、确定性子集重建（`subset-font.py`、`font-requirements.txt`）、签名初始化与校验（`setup-android-signing.py`、`android-signing.py`）、Linux 打包（`build-android.sh`）与 APK 校验（`verify-apk.py`）；对应 Python 回归测试为 `test_font.py`、`test_android_signing.py`、`test_verify_apk.py` |
| `tests/` | 核心公式（`core.rs`）、持久化（`storage.rs`）及 UI/IME/滚动/失焦测试（`ui.rs`、`ui_storage.rs`） |

- **Cargo 特性**：默认无图形依赖，仅编译核心与存储层；启用 `--features ui` 后在桌面端使用软件渲染器，在 Android 端启用 `backend-android-activity-06`（Skia）。

## 4. 存储与 Android 适配

- **原子持久化**：Android 端保存在内部私有目录 `config.json`（`version = 1`，仅存原始输入字符串、模型名、主题与字号）。写入时通过 `0o600` 临时文件 + `sync_all` + `rename` 原子替换；兼容截取旧版 4 模型配置前两组；遇到损坏文件先备份为 `config.broken-*.json`，遇到未知版本号或超 `1 MiB` 文件则进入只读保护。
- **内嵌中文字体**：编译期静态嵌入 [RelayCalcSansSC-Regular.otf](./assets/fonts/RelayCalcSansSC-Regular.otf)（家族名 `Relay Calc Sans SC`），由 Noto Sans CJK SC Regular v2.004 裁剪并改名，保留 OFL 1.1 许可及版权元数据。`gb2312-ui-v1` 子集保留 GB2312 全集（含 6763 汉字）、ASCII、常用标点及所有 Rust/Slint 字面量用字；从 16,437,364 字节缩至 1,896,680 字节。普通构建仅运行标准库离线检查，不需要下载字体或安装 fontTools；重建需使用固定版本工具，见 [assets/fonts/README.md](./assets/fonts/README.md)。生僻模型名仍依赖系统字体回退，需真机确认。
- **输入法与光标手柄适配**：Android 端价格输入框采用 `InputType.text` 绕开 Slint 1.14 `CommitComposition` 在 `decimal` 模式下误拒小数点后数字的问题，由 Rust 模型层统一校验；同时在 Android 后端按 `anchor_origin.y + render_offset_y` 对齐单光标蓝色水滴手柄顶端与闪烁光标底边，兼容状态栏安全区偏移。
- **自适应窗口高刷新率**：在 `InitWindow` 与 `GainedFocus` 时，通过 `AndroidApp::run_on_java_main_thread` 设置 `WindowManager.LayoutParams.preferredRefreshRate` 请求同分辨率高刷档位（优先 `120 Hz ± 0.5 Hz`，次选 `< 120 Hz` 最高高刷档，否则选 `> 120 Hz` 最低档；仅 `≤ 60 Hz` 时保持系统默认），不叠加原生 Surface 帧率提示。
- **VSync 垂直同步帧节奏**：前台存在动画或待重绘内容时，Android 后端通过 `AChoreographer_postFrameCallback` 随屏幕垂直同步推进动画并渲染，取代固定 `10 ms` 轮询；静止与后台时不空转续订，若帧回调异常或超 `100 ms` 未到达则自动回退 `10 ms` 轮询。
- **16 KB 页对齐**：原生库链接开启 `max-page-size=16384`，配合 `zipalign -P 16` 与 `verify-apk.py` 静态核验 `PT_LOAD` 段对齐。

## 5. 本地测试与构建

```bash
# 字体覆盖、脚本语法与校验器自测
python3 -I scripts/check-font.py
python3 -I scripts/test_font.py -v
bash -n scripts/build-android.sh
python3 -I scripts/test_android_signing.py -v
python3 -I scripts/test_verify_apk.py -v

# 格式、测试与严格 Clippy（Rust 1.90.0，共 95 项测试）
cargo fmt --all -- --check
cargo test --locked --features ui
cargo clippy --locked --all-targets --features ui -- -D warnings

# 桌面端预览（内存存储，不写盘）
cargo run --locked --features ui
```

**Android 打包（Linux x86_64）**：配置 JDK 17、Android SDK（`platforms;android-34`、`build-tools;35.0.0`）、NDK `28.2.13676358` 及 `cargo-apk 0.10.0`，并按 [ANDROID-SIGNING.md](./ANDROID-SIGNING.md) 完成固定签名的一次性配置后，运行 `bash scripts/build-android.sh`。构建要求 `ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_SIGNING_CERT_SHA256` 四个环境输入；GitHub Actions 只在打包步骤注入同名 Secrets，缺失或证书指纹不符时直接失败，不回退临时证书。

cargo-apk 0.10.0 仅使用隔离的一次性 **packaging-only** 密钥生成打包中间件，避免其命令/错误输出接触正式密码；最终对齐后的 APK 由固定密钥单独签名，并核对其 SHA-256 证书指纹。只分发 `dist/relay-price-calc-m-arm64.apk`，同时输出 `SHA256SUMS`、`BUILD-INFO.txt` 与 `legal/`；临时密钥、正式密钥恢复文件均不上传。保持包名、固定证书及不回退的版本号即可覆盖升级并保留本机数据；从已发布的一次性测试签名包迁移仍需先卸载一次。
