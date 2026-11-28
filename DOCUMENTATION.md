# 项目文档（relay-price-calc-m）

本文档完整说明 `relay-price-calc-m`（当前版本 `v0.2.3`）的功能用法、计算与判等规则、代码架构、数据持久化协议、Android 平台适配细节及开发构建流程。

---

## 1. 项目概览

`relay-price-calc-m` 是上游桌面项目 [A-2788553793/relay-price-calc](https://github.com/A-2788553793/relay-price-calc) 的离线 Android 移植版，采用 **Rust 1.90.0 + Slint 1.14.1** 构建，用于在手机端横向比较两个 AI 模型 / 中转渠道的综合单价。

### 核心设计原则
- **零权限、纯离线**：APK 不声明 `INTERNET` 或外部存储读写权限；所有计算与持久化均在本机完成。
- **核心与界面解耦**：计价公式、表单状态与存储协议均位于无 UI 依赖的纯 Rust 模块，可在无图形环境下独立测试。
- **崩溃安全持久化**：每次编辑即时通过临时文件 + `sync_all` + 原子 `rename` 写入应用私有目录，不依赖 Android 生命周期回调。
- **可复现与防篡改护栏**：锁定 Rust 工具链、`Cargo.lock`、Slint 小版本、字体 SHA-256 及 APK 16 KB 页对齐静态校验。

---

## 2. 使用说明

### 2.1 主界面（模型价格对比）
主页面自上而下包含：
1. **顶部操作栏**：提供「设置」「关于」「全部清空」三个触控按钮（最小触控高度 `44px`，随字号缩放）。
2. **结论卡片**：实时显示当前对比结果（哪一方更便宜及节省百分比，或提示补充输入 / 修正错误）。
3. **双模型输入卡片（模型 1 / 模型 2）**：
   - **自定义名称**：默认显示 `模型1`、`模型2`；可输入最多 `30` 个 Unicode 字符（如渠道名或模型名），清空名称后自动回退为默认名。
   - **清除此项**：仅清空当前模型的 5 个价格/缓存率输入框，保留自定义模型名及另一模型数据。
   - **5 个计价字段**（相同货币与每百万 token 单价）：
     - `输入`（Input 价格，占位提示 `0`）
     - `输出`（Output 价格，占位提示 `0`）
     - `缓存写入`（Cache Write 价格，占位提示 `0`）
     - `缓存读取`（Cache Read 价格，占位提示 `0`）
     - `平均缓存率（%）`（范围 `0 ~ 100`，可带或不带 `%`）
   - **单卡价格系数**：实时展示该模型的计算系数；当前唯一最低或并列最低时高亮边框并标注「当前最低」。
4. **价格排名列表**：按价格系数从低到高排列已参与比较的模型，非最低项展示「最便宜的比它便宜……」。

### 2.2 输入容错与参与规则
- **字符归一化**：自动忽略首尾空白；支持全角数字（`０`–`９`）、全角点与中文句号（`．`、`。`）、全角与半角百分号（`％`、`%`）以及科学计数法（如 `1e-3`）。
- **空模型 vs 显式零值**：
  - 某模型 5 个字段**全部空白**时视为「未填写」，显示 `—`，不报错也不参与排名；
  - 只要填写了任意字段，其余空白字段按 `0` 参与计算；显式填入 `0` 同样视为有效参与模型。
- **单模型错误隔离**：负数、非数字、缓存率超过 `100%` 或浮点计算溢出时，仅在对应字段/卡片下以红字提示并将该模型排除在排名之外，不影响另一模型独立计算。

### 2.3 设置页与关于页
- **设置页**：
  - **外观主题**：支持浅色 / 深色模式即时切换。
  - **字号缩放**：支持 `12`–`20`（默认 `14`），全局卡片、输入框、按钮与说明文字按 `text_size / 14.0` 同步缩放。
  - **离线保存状态**：实时展示本机自动保存状态或异常提示。
- **关于页**：展示版本号 `0.2.3`、开源协议、上游与本项目仓库地址、「在浏览器打开项目主页」按钮（通过系统 `ACTION_VIEW` Intent 拉起外部浏览器）以及 `AboutSlint` 官方署名组件。

---

## 3. 计价公式与数值规则

### 3.1 价格系数公式
设平均缓存率为 `p`（`0 ~ 100`），命中率 `r = p / 100`，未命中率 `m = 1 − r`：

```text
价格系数 = (输入 + 输出) × (1 − r) + (缓存读取 + 缓存写入) × r
```

> **说明**：该系数沿用上游定义的加权单价指标，用于横向对比不同渠道的相对高低，不假定单次真实请求的输入与输出 token 数量相等。

**基准示例**：输入 `3`、输出 `15`、缓存写入 `3.75`、缓存读取 `0.3`、平均缓存率 `80`：
- 未命中部分：`(3 + 15) × 0.2 = 3.6`
- 命中部分：`(0.3 + 3.75) × 0.8 = 3.24`
- 价格系数：`3.6 + 3.24 = 6.84`

### 3.2 判等、排序与节省比例
- **相对容差判等**：使用 `RELATIVE_EPSILON = 1e-12`。当 `|c1 − c2| <= max(|c1|, |c2|) × 1e-12` 时判定为价格相同（`Verdict::Equal`），避免十进制浮点尾差导致误判。
- **非传递容差分组排序**：`calc::rank` 先按 `f64::total_cmp` 精确升序排列，再以每组最小值为锚点将容差范围内的条目归为同一并列组并恢复原始模型序号，防止近似相等链式传递。
- **节省百分比**：以较贵模型系数 `dear` 为分母：
  ```text
  saving(%) = (dear − best) / dear × 100
  ```
  当 `dear <= 0` 时返回 `0%`；展示时保留 1 位小数，若存在真实价差但 `saving < 0.05%`，显示为 **「不到0.1%」**，绝不将真实差价四舍五入表述为 `0.0%`。
- **系数格式化**：非零且绝对值 `< 1e-4` 时使用科学计数法（`{value:.3e}`），其余保留最多 4 位小数并去除末尾多余的 `0` 和小数点。

---

## 4. 目录结构与模块职责

```text
relay-price-calc-m-release/
├── Cargo.toml                 # 包配置、特性开关与 cargo-apk Android 元数据
├── Cargo.lock                 # 锁定的完整 Rust 依赖图
├── rust-toolchain.toml        # 固定 Rust 1.90.0（含 rustfmt、clippy）
├── build.rs                   # 编译 ui/app.slint（fluent 风格 + 静态嵌入字体资源）
├── src/
│   ├── lib.rs                 # 库入口与 Android NativeActivity 入口 android_main
│   ├── main.rs                # 桌面端预览入口（需开启 --features ui）
│   ├── calc.rs                # 纯计价逻辑：Prices、容差比较、排序、数字解析与格式化
│   ├── model.rs               # 无 UI 表单状态：双模型输入、错误定位、排名与结论生成
│   ├── storage.rs             # 本地持久化：AppConfig、原子写入、坏文件备份与版本护栏
│   ├── app.rs                 # Slint 视图模型桥接：双向状态刷新、事件回调与存储触发
│   └── android.rs             # Android JNI 辅助：通过系统 Intent 打开项目主页 URL
├── ui/
│   └── app.slint              # Slint 界面定义：主题、自定义触控按钮、模型面板、设置与关于页
├── assets/fonts/              # 内嵌 NotoSansCJKsc-Regular.otf（v2.004）及 OFL 1.1 许可
├── android/res/               # Android 应用图标（ic_launcher.xml）与基础主题（styles.xml）
├── scripts/
│   ├── build-android.sh       # Linux x86_64 APK 构建、16KB 对齐、临时签发与静态验包脚本
│   ├── verify-apk.py          # APK Manifest、零权限、arm64 ELF PT_LOAD 与 ZIP 16KB 对齐校验器
│   ├── test_verify_apk.py     # verify-apk.py 的合成二进制单元测试
│   ├── check-font.py          # 字体哈希、OFL 一致性与源码可见字符 cmap 覆盖率检查
│   └── check-build-cli.py     # cargo-apk 0.10.0 CLI 参数兼容性静态核对
├── tests/
│   ├── core.rs                # 公式、边界、解析、排序、序列化与双模型隔离测试（62 项）
│   ├── storage.rs             # 原子保存、权限、损坏备份、旧版 4 模型兼容与异常护栏测试（16 项）
│   ├── ui.rs                  # Slint 软件渲染、触控滚动、清空同步与 Android IME 小数回归测试（2 项）
│   └── ui_storage.rs          # UI 交互触发即时保存与重开窗口完整恢复联调测试（1 项）
└── .github/workflows/
    └── android.yml            # GitHub Actions 全量检查与测试签名 APK 自动化构建流水线
```

### Cargo Features 设计
- **默认（无 feature）**：仅编译 `calc`、`model`、`storage`（仅依赖 `serde` 与 `serde_json`），无需图形库即可运行核心与存储测试。
- **`ui` feature**：
  - **非 Android 目标**（桌面开发与 CI 测试）：启用 `slint`（`backend-winit-x11` + `renderer-software`）与 `i-slint-core`（供集成测试注入合成输入法事件）。
  - **Android 目标**：启用 `slint`（`backend-android-activity-06`，底层使用 Skia 渲染）与 `jni`。

---

## 5. 本地存储协议与数据安全

配置文件路径为 Android 应用内部私有目录下的 `config.json`（由 `AndroidApp::internal_data_path()` 提供，桌面预览默认使用 `ConfigStore::memory()` 不落盘）。

### 5.1 JSON 结构（`SCHEMA_VERSION = 1`）
```json
{
  "version": 1,
  "form": {
    "models": [
      {
        "name": "模型1",
        "values": ["3", "15", "3.75", "0.3", "80"]
      },
      {
        "name": "模型2",
        "values": ["", "20", "", "", ""]
      }
    ]
  },
  "dark_mode": false,
  "text_size": 14
}
```

> **注意**：磁盘仅保存用户的**原始输入字符串**（包括尚未修正的非法文本）和外观配置，不保存派生的价格系数或排名结果，重开应用后由当前公式实时重算。

### 5.2 兼容性与防损坏机制
1. **原子落盘与权限限制**：写入时先在同目录创建模式为 `0o600` 的唯一临时文件 `.config-<pid>-<nanos>-<seq>.tmp`，执行 `file.sync_all()` 后 `rename` 覆盖 `config.json`，最后同步父目录项。
2. **旧版 4 模型向下兼容**：读取 `v0.2.0`/`v0.2.1` 遗留的 4 模型数组时，自动截取前 2 组模型与设置，加载阶段不改写原文件，待用户下次编辑时再按双模型结构写入。
3. **损坏自动备份**：若 JSON 解析失败，先将原文件完整备份为 `config.broken-<suffix>.json` 并同步磁盘后才回退默认值；若备份失败则进入只读保护模式（`blocked = true`），拒绝覆盖原文件。
4. **前向版本与体积保护**：若检测到未知 `version`（非 `1`）或文件超过 `1 MiB`（`MAX_CONFIG_BYTES`），立即阻断自动保存并保留原文件不变。

---

## 6. Android 平台关键适配细节

1. **中文字体静态内嵌**：Android 系统字体映射存在差异，项目通过 `build.rs` 的 `EmbedResourcesKind::EmbedFiles` 将未经修改的 `NotoSansCJKsc-Regular.otf`（v2.004）直接编译进二进制，并在 `MainWindow` 中指定 `default-font-family: "Noto Sans CJK SC"`。`scripts/check-font.py` 负责校验源码全部可见字面量均被字体 `cmap` 覆盖。
2. **Android 输入法小数点修复（`PriceInput`）**：
   - Slint 1.14 的 Android `NativeActivity` 后端在每次输入法按键时通过 `CommitComposition` 发送整段替换文本，而核心 `TextInput` 在 `InputType.decimal` 模式下会先按旧选区拼接候选文本再做数字校验（例如 `1.` 后继续输入 `5` 会把整段 `1.5` 误拼成 `1.1.5` 从而拒收）。
   - 因此 `PriceRow` 在 Android 平台自动切换为 `InputType.text`（桌面端保持 `InputType.decimal`），由 Rust 侧 `model.rs` / `calc.rs` 统一承担数值合法性校验，确保各种国产与系统输入法均可顺畅输入小数、全角字符与百分号。
3. **清屏双向同步与单层边框**：`PriceRow` 采用模型单向供值，配合 `changed value => { if input.text != root.value { input.text = root.value; } }` 保证真机键入后点击「清除此项 / 全部清空」能立即清空控件内部编辑缓冲。
4. **16 KB 内存页兼容**：Android 构建通过 `RUSTFLAGS` 传入 `-Wl,-z,max-page-size=16384` 与 `-Wl,-z,common-page-size=16384`，打包时执行 `zipalign -P 16 -f -v 4`，并由 `scripts/verify-apk.py` 逐段核验 `lib/arm64-v8a/*.so` 的 `PT_LOAD` 对齐属性。

---

## 7. 本地开发、测试与构建指南

### 7.1 环境要求
- **Rust 工具链**：`1.90.0`（仓库 `rust-toolchain.toml` 已锁定，含 `rustfmt` 与 `clippy`）。
- **Python 3**：标准库即可运行全部辅助校验脚本。
- **桌面 UI 测试依赖（Linux）**：`pkg-config`、`libfontconfig1-dev`、`libfreetype6-dev`、`libxkbcommon-dev`、`libxkbcommon-x11-dev`、`libx11-xcb-dev`、`libxcb-render0-dev`、`libxcb-shape0-dev`、`libxcb-xfixes0-dev`、`libxcb-xkb-dev`。

### 7.2 常用检查与测试命令

```bash
# 1. 字体哈希、许可一致性与源码字符覆盖率检查
python3 scripts/check-font.py

# 2. 打包脚本语法与 APK 校验器自身单元测试
bash -n scripts/build-android.sh
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_verify_apk.py -v

# 3. 代码格式检查
cargo fmt --all -- --check

# 4. 纯核心与存储层测试 + 严格 Clippy（无需图形依赖，共 78 项测试）
cargo test --locked --no-default-features
cargo clippy --locked --no-default-features --all-targets -- -D warnings

# 5. 含桌面 Slint 软件渲染与 Android IME 模拟的完整测试 + Clippy（共 81 项测试）
cargo test --locked --features ui
cargo clippy --locked --all-targets --features ui -- -D warnings

# 6. 桌面端启动预览窗口（内存存储模式，不写盘）
cargo run --locked --features ui
```

### 7.3 构建 Android 测试签名 APK

标准打包脚本 `scripts/build-android.sh` 面向 **Linux x86_64** 主机（与 GitHub Actions 环境一致）：

1. 准备 **JDK 17**，安装 Android SDK `platforms;android-34`、`build-tools;35.0.0` 与 NDK `28.2.13676358`（r28c），设置 `ANDROID_HOME`。
2. 安装 Rust Android 目标与固定版本的打包工具：
   ```bash
   rustup target add aarch64-linux-android --toolchain 1.90.0
   cargo install --locked cargo-apk --version 0.10.0
   python3 scripts/check-build-cli.py
   ```
3. 执行构建与静态验包：
   ```bash
   bash scripts/build-android.sh
   ```
4. 构建产物位于 `dist/`：
   - `dist/relay-price-calc-m-arm64-test.apk`：通过 `apksigner`（v2/v3）、`zipalign -P 16` 与 `verify-apk.py` 校验的测试包
   - `dist/SHA256SUMS`：APK SHA-256 校验和
   - `dist/BUILD-INFO.txt`：构建工具版本、源码提交与测试签名说明
   - `dist/legal/`：项目 MIT 许可证、`THIRD-PARTY-NOTICES.md` 及字体/Slint 许可副本

> **关于安装升级的重要提示**：`build-android.sh` 与云端 CI 每次运行都会生成全新的一次性测试密钥（运行结束即销毁）。不同次构建产出的同包名 APK 因签名证书不同**无法直接覆盖安装**；重装前需先卸载旧版（卸载会清除应用私有目录中的 `config.json`）。若需在不卸载正式版的前提下并存测试，需使用独立的 Android `package` 包名打包旁装。

---

## 8. 关联文档索引

- [README.md](./README.md)：项目简介、公式速览与下载入口
- [VERIFICATION.md](./VERIFICATION.md)：各版本自动化测试、CI 构建记录与已知交付边界
- [ANDROID-CHECKLIST.md](./ANDROID-CHECKLIST.md)：Android 真机逐项验收清单
- [THIRD-PARTY-NOTICES.md](./THIRD-PARTY-NOTICES.md)：上游源码、Slint 1.14.1、内嵌字体及系统依赖许可声明
