# 第三方软件与开源许可声明

本项目在开发与打包过程中使用了以下上游源码、界面框架、内嵌字体及平台依赖。CI 打包会自动将本文件与 `licenses/` 目录随产物一并分发。

---

## 1. 上游计价逻辑
- **来源**：[A-2788553793/relay-price-calc](https://github.com/A-2788553793/relay-price-calc)
- **许可协议**：MIT License（保留原作者 `Copyright (c) 2026 A-2788553793`，全文见 [LICENSE](./LICENSE)）。

## 2. Slint 1.14.1
- **版权声明**：Copyright © SixtyFPS GmbH `<info@slint.dev>`
- **许可协议**：Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0（本地副本见 [licenses/Slint-Royalty-free-2.0.md](./licenses/Slint-Royalty-free-2.0.md)，[上游原文](https://github.com/slint-ui/slint/blob/v1.14.1/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md)）。
- **本地修改**：[随应用集成的 `i-slint-core` 1.14.1](./vendor/i-slint-core-1.14.1/) 来自 crates.io 发布包（SHA-256 `dc140f1218cfc4451b9e8753306c42afbcaf0386cc888e53664c1a5f5330ae19`），将 [Flickable 惯性滚动](./vendor/i-slint-core-1.14.1/items/flickable.rs) 改为按松手前触点速度计算初速、参照 Android OverScroller 样条模型决定滑行距离与时长并调整减速曲线，并提高[贝塞尔曲线求值精度](./vendor/i-slint-core-1.14.1/animations.rs)。已识别的拖动在滚动边缘也会触发应用的失焦处理。[文本输入框](./vendor/i-slint-core-1.14.1/items/text.rs)在窗口内的位置改变时（如为避让软键盘自动滚动）会重新向输入法发送光标位置，使 Android 光标水滴手柄跟随移动。保留上游许可和版权声明。
- **Android 后端修改**：[随应用集成的 `i-slint-backend-android-activity` 1.14.1](./vendor/i-slint-backend-android-activity-1.14.1/) 来自 crates.io 发布包（SHA-256 `38c42a78b1ace78c7fa4ba42de61ba85799342c0b8c62adca33f3132dab427c6`），改为按需使用 Android 的 `AChoreographer` 帧回调，并以光标底边与画布偏移定位[插入手柄](./vendor/i-slint-backend-android-activity-1.14.1/javahelper.rs)。其他平台不受影响。
- **署名提示**：应用「关于」页包含 Slint 官方 `AboutSlint` 署名组件，二次构建或分发时请保留该署名。

## 3. Relay Calc Sans SC 字体（Noto Sans CJK SC 子集）
- **随包文件**：[RelayCalcSansSC-Regular.otf](./assets/fonts/RelayCalcSansSC-Regular.otf)，由 Noto Sans CJK SC Regular v2.004 裁剪并改名；不是未经修改的上游字体。
- **版权声明**：Copyright © 2014–2021 Adobe (http://www.adobe.com/)。Noto is a trademark of Google Inc.；本子集未获上游背书，保留原版权、商标说明与字体内的 OFL 元数据。
- **修改范围**：`gb2312-ui-v1`，保留 GB2312 全集、ASCII、常用标点及 Rust/Slint 字面量用字；从 16,437,364 字节缩至 1,896,680 字节。源码用字覆盖、大小与校验值由离线脚本检查；自定义名称中的生僻字依赖系统字体回退，需真机确认。
- **许可协议**：SIL Open Font License 1.1（完整协议见 [assets/fonts/LICENSE](./assets/fonts/LICENSE) 与 [licenses/NotoSansCJK-OFL.txt](./licenses/NotoSansCJK-OFL.txt)；上游来源、重建方法与 SHA-256 校验值见 [assets/fonts/README.md](./assets/fonts/README.md) 和 [subset.json](./assets/fonts/subset.json)）。
- **范围说明**：该字体及其修改版独立遵循 OFL 1.1，不受本项目源码的 MIT License 约束。

## 4. 其他 Rust 与系统依赖
- 所有 Rust 传递依赖的精确版本均锁定于 [Cargo.lock](./Cargo.lock)。
- Android 目标使用 `android-activity`、`jni`、`Skia / skia-safe` 等组件；Linux 开发预览额外依赖 `winit` 与软件渲染器；中文主字形由随包字体渲染，其他缺失字符回退至系统字体。
- 上述依赖均各自保留原有版权与开源协议。如计划面向公众做大规模二进制发行，建议基于实际构建目标的完整依赖图补充详尽的第三方清单（包含 Skia 及其内嵌子依赖）。
