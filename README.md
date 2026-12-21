# RECODE：GTA V 增强版中文字体包安装器

作者：**Kupetis**

GTA V 增强版（Enhanced）的组件安装器，后端用 Rust，界面用 Tauri 2 + React。它把字体、字幕、HUD、画面、车流、武器参数等「组件」（kit）合成进游戏的 `update.rpf` 和 `update2.rpf`，并负责备份、增量安装、一键还原、`.gtakit` 导入导出和程序内更新。

## 许可

源码以 [MIT 许可证](LICENSE) 发布：可以使用、修改和二次分发，包括商用。分发原样或修改后的代码时，必须保留 `LICENSE` 里的版权声明和作者名 Kupetis。

下面这些不在 MIT 许可范围内，也不在这个仓库里：

- 游戏本身的文件、从游戏里提取的数据，以及解密归档所需的密钥文件，版权归 Rockstar Games 所有。
- 组件（`kits` 文件夹）。其中第三方作者的组件（例如 VisualV）归原作者所有。
- 第三方名称和标志，例如 `crates/app/web/src/assets/visualv.png`，归各自的所有者。
- 依赖库各自按自己的许可证发布，见 `Cargo.lock` 和 `crates/app/web/package-lock.json`。

## 仓库结构

| 路径 | 职责 |
| --- | --- |
| `crates/rage` | RPF 归档、缓存、资源、文本、脚本和字体容器格式 |
| `crates/fontkit` | 字体读取、轮廓和字形处理 |
| `crates/engine` | kit 配置、虚拟文件系统、操作调度和合成 |
| `crates/features` | 各类 kit 操作 |
| `crates/install` | 游戏检测、备份、安装事务、恢复和导入 |
| `crates/update` | 发布清单、验签、下载和更新 |
| `crates/app` | 图形界面（Tauri），前端在 `crates/app/web` |
| `crates/cli` | 命令行入口 |
| `crates/devtools` | 开发工具：提取、打包、校验、发布和 key 签发 |
| `xtask` | 质量检查 |

设计文档在 `docs/`：功能清单、架构、前端命令、kit 格式标准、操作参考，以及线上「资产不兼容」校验文件表。

## 构建

需要 Windows、Rust 1.99.1（带 rustfmt 和 Clippy）、MSVC 构建工具、Windows SDK 和 Node.js。

```powershell
cd crates/app/web
npm ci
cd ../../..
cargo xtask check
cargo build --release -p cli -p app
```

`cargo xtask check` 会依次构建前端、检查格式、跑 Clippy 和测试，并检查依赖方向和函数规模。部分测试要读真实的游戏文件和安装器目录，找不到时会跳过或报错，可以用测试里写明的环境变量改路径。

运行时需要游戏的密钥文件（`gtav_hash_lut.dat`、`gtav_ng_key.dat`、`gtav_ng_decrypt_tables.dat`）。仓库不提供这些文件，请自行准备，放到安装器文件夹或设置 `RUST_ORACLE_CONTAINER`。

## 二次分发须知

- 保留 `LICENSE` 和作者名。
- 程序内更新默认从原作者的发布页下载（`crates/update/src/manifest.rs` 里的 `DEFAULT_REPO` 和 `DEFAULT_PUBLIC_KEY_B64`）。发布自己的版本前，请换成你自己的仓库和签名公钥，否则你的用户会被更新回原版。
- 授权 key 的签名公钥也在 `manifest.rs` 里；签发 key 用的私钥不在仓库里。

## 线上使用

修改游戏文件可能违反游戏的服务条款。有些文件被改动后，进公开战局时会提示「资产不兼容」。「红玩模式」会故意改动其中一个文件，让开着红玩模式的玩家进不了公开战局。

---

# RECODE: GTA V Enhanced component installer

By **Kupetis**. A Rust + Tauri installer that composes components (fonts, subtitles, HUD, visuals, traffic, weapon stats and more) into GTA V Enhanced's `update.rpf` and `update2.rpf`, with backups, incremental installs, restore, `.gtakit` import and export, and in-app updates.

Released under the [MIT License](LICENSE). You may use, modify and redistribute it; keep the copyright notice with the author's name. Game files, extracted game data, decryption keys, kits and third-party logos are not part of this repository and are not covered by the license. Before shipping your own build, change `DEFAULT_REPO` and `DEFAULT_PUBLIC_KEY_B64` in `crates/update/src/manifest.rs` to your own repository and key.
