# Android 固定签名

Android 用签名证书判断两个 APK 是否属于同一个应用。现在发布到 Actions 产物的 APK 必须使用同一份私钥签名，并核对固定证书的 SHA-256 指纹；缺少配置或校验失败就停止，**不会改用一次性测试密钥**。

产物文件名是 `relay-price-calc-m-arm64.apk`，Actions artifact 名是 `relay-price-calc-m-arm64-apk`。`BUILD-INFO.txt` 记录公开的证书指纹，`SHA256SUMS` 校验 APK 文件本身。

> 已安装的旧版一次性测试签名 APK 无法直接覆盖升级到新证书，首次迁移仍需卸载旧版（卸载会清除本机记录）。之后持续使用同一密钥、保持包名并遵守 Android 的版本规则，就可以覆盖升级。固定签名不等于已完成商店上架或真机兼容性认证。

## 必需的四项 GitHub Actions secrets

在仓库 **Settings → Secrets and variables → Actions → Repository secrets** 配置：

| 名称 | 内容 |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | 长期保存的 PKCS12（`.p12`）文件的标准 base64 编码。编码不是加密，须与原文件一样保密。 |
| `ANDROID_KEYSTORE_PASSWORD` | keystore 与所选私钥共用的密码。 |
| `ANDROID_KEY_ALIAS` | PKCS12 中要用来签名的私钥 alias；不要求 `androiddebugkey`。 |
| `ANDROID_SIGNING_CERT_SHA256` | 对应证书的 SHA-256 指纹，64 位十六进制；也接受带冒号的格式。不是 APK 文件或 keystore 文件的哈希。 |

请把 `.p12` 和密码分别备份在仓库外的私人位置，并保存 alias、证书指纹。**不要每次构建重新生成，不要丢失、覆盖或随意更换。** GitHub secrets 不能替代可恢复的离线备份。签名私钥泄露或丢失后，普通直接安装的 APK 无法仅靠改配置继续沿用原签名升级。

PKCS12 需包含选定 alias 的私钥，不能只导入证书。项目脚本使用同一个密码解锁 keystore 和私钥；不同密码的现有 key 应先在安全环境中转换成满足此约定的 PKCS12。不要把密码或 base64 粘贴到工单、聊天、构建日志或命令行参数里。

## 可选的一次性初始化脚本

脚本**不会被 CI 或普通打包调用**，不会自行上传。需要 Python 3 和 JDK 17（`keytool`）。它拒绝在仓库内创建密钥，也拒绝覆盖已有 `.p12`。

以下命令由你主动在本机运行；`D:/Private/...` 只是示例，先换成自己的私人目录并检查该目录权限。Linux 可使用 `/home/你的用户名/private/...`。Windows 应用文件系统 ACL 限制目录访问，脚本的 POSIX 权限设置不能代替 Windows ACL。

```bash
python scripts/setup-android-signing.py create --directory "D:/Private/relay-price-calc-m-signing" --alias relay-price-calc-m
```

脚本会隐藏输入并二次确认密码，创建 RSA 3072 / SHA256withRSA、有效期 10000 天的 `relay-price-calc-m.p12`，只显示文件路径和公开的证书指纹。先把它与密码安全备份，**以后复用这个文件，不要再次创建另一把钥匙**。

如果手中已有长期使用的 PKCS12，可跳过 create，继续使用原文件和正确 alias。指纹可在本机用隐藏密码提示查看（只查看，不必导出私钥）：

```bash
keytool -list -v -storetype PKCS12 -keystore "D:/Private/relay-price-calc-m-signing/relay-price-calc-m.p12" -alias relay-price-calc-m
```

### 明确确认后上传

已安装并登录 GitHub CLI（`gh`）时，可主动运行下列命令。仓库名必须明确填写，脚本不会猜测当前 remote；它先验证文件和 alias，再要求输入完整 `OWNER/REPO`，只有完全匹配才上传/替换上表四项 secrets。内容通过 stdin 交给 `gh`，不放进参数或临时 base64 文件。

```bash
python scripts/setup-android-signing.py upload --keystore "D:/Private/relay-price-calc-m-signing/relay-price-calc-m.p12" --alias relay-price-calc-m --repo A-2788553793/relay-price-calc-m
```

上传四项不是原子操作；如果网络中断或权限错误，使用**相同密钥、相同密码、相同 alias**重新执行，直至四项全部成功。全部上传后可用 `gh secret list --repo A-2788553793/relay-price-calc-m` 仅检查名称。脚本不会提交代码、触发构建、发布 Release 或自动轮换密钥。不要用 `--body 密码` 之类命令把秘密写进 shell 历史。

也可以直接在 GitHub 页面逐项添加；请用可信的本地工具编码 PKCS12，不要使用在线 base64 网站。生成真实密钥和上传 secrets 都需要仓库维护者自行明确操作。

## 构建时如何保护密钥

- `.github/workflows/android.yml` 只把四项 secrets 注入到打包/签名步骤，不写到 job 环境、`GITHUB_ENV` 或普通检查步骤；不运行 PR 代码，不增加写仓库权限。
- `scripts/build-android.sh` 禁用命令跟踪，先把 secrets 从子进程公共环境移除；仅校验/签名辅助命令取得必要输入。密码通过工具的 `env:` 选项提供，工具错误输出不会直接回显秘密。
- 校验后的 PKCS12 仅恢复在权限收紧的临时工作目录中，校验失败立即删除；构建结束或错误退出时 EXIT trap 删除整个临时目录。SIGKILL、主机断电等无法执行 trap 的情况仍由隔离的一次性 CI runner 回收；本地使用后也应检查私人临时目录。
- `cargo-apk 0.10.0` 的 release 打包本身要求签名，且 `ndk-build 0.10.0` 会把其密码写入进程参数。因此它只获得一个临时 **PACKAGING ONLY** 密钥，绝不获得固定签名密码；这把临时钥匙不是分发备用方案。
- 脚本只取 cargo-apk 的 unsigned `*-unaligned.apk`，执行 `zipalign -P 16`，再用固定私钥签名并确认最终 APK **只有一个签名者，且证书指纹匹配**。临时包装签名的 APK 不进入 `dist/` 或 artifact。
- 原有锁定依赖、`Cargo.lock` 前后哈希检查、签名校验、ZIP/ELF 16KB 检查、包名/API/ABI/权限检查及许可文件打包全部保留。只有所有检查通过才复制最终 APK；旧的已知 APK 输出会在开始构建时移除，失败不会伪装成新产物。
- `.gitignore` 屏蔽 `.keystore`、`.jks`、`.p12`、`.pfx` 和常见 base64/备份扩展名，但忽略规则不是安全边界，私人密钥仍应放在仓库外，也不要手动强制加入 Git。

本地正式打包仍只支持 Linux x86_64，要求与 workflow 相同的 Rust/SDK/NDK。运行前从安全来源设置上述四项环境变量；不要在共享终端中直接打印或把密码写到命令行。未配置任意一项时，打包会明确失败，不会生成测试签名替代品。

## 不编译 Android 的自测

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_android_signing.py -v
bash -n scripts/build-android.sh
python3 scripts/check-build-cli.py
```

JDK 17 的 `keytool` 用于创建和销毁短期 TEST keystore。配置 `ANDROID_HOME` 且其中有 `build-tools/35.0.0/lib/apksigner.jar` 时，还会真实签名两份合成 APK，验证同一证书复用；没有 SDK 时只跳过这一项。Linux 上额外运行 shell 集成夹具，覆盖缺少/无效输入、Cargo 阶段失败后的清理、不泄露到 Cargo 环境及不留下旧 APK；其他平台跳过此 Linux 专用测试。所有测试均不生成正式密钥，不接触 GitHub secrets，不要求完整 Android 编译。
