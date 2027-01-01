<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule 标志" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — 一款现代、开源的 eD2K 与 Kad 文件共享网络客户端，兼容 eMule。
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="构建状态" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 质量门禁" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 测试覆盖率" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="许可证：GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="文档" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">文档</a> ·
    <a href="#下载">下载</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">功能特性</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">演示视频</a> ·
    <a href="https://njmule.github.io/njMule/developer">开发者</a> ·
    <a href="../CHANGELOG.md">更新日志</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>简体中文</strong> — 其他语言 (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <a href="README.da.md">Dansk</a> ·
        <a href="README.de.md">Deutsch</a> ·
        <a href="README.et.md">Eesti</a> ·
        <a href="README.es.md">Español</a> ·
        <a href="README.fr.md">Français</a> ·
        <a href="README.gl.md">Galego</a> ·
        <a href="README.it.md">Italiano</a> ·
        <a href="README.lv.md">Latviešu</a> ·
        <a href="README.lt.md">Lietuvių</a> ·
        <a href="README.hu.md">Magyar</a> ·
        <a href="README.nl.md">Nederlands</a> ·
        <a href="README.nb.md">Norsk bokmål</a> ·
        <a href="README.pl.md">Polski</a> ·
        <a href="README.pt-BR.md">Português (Brasil)</a> ·
        <a href="README.pt-PT.md">Português (Portugal)</a> ·
        <a href="README.ro.md">Română</a> ·
        <a href="README.sq.md">Shqip</a> ·
        <a href="README.sl.md">Slovenščina</a> ·
        <a href="README.fi.md">Suomi</a> ·
        <a href="README.sv.md">Svenska</a> ·
        <a href="README.vi.md">Tiếng Việt</a> ·
        <a href="README.tr.md">Türkçe</a> ·
        <a href="README.el.md">Ελληνικά</a> ·
        <a href="README.bg.md">Български</a> ·
        <a href="README.ru.md">Русский</a> ·
        <a href="README.uk.md">Українська</a> ·
        <a href="README.ar.md">العربية</a> ·
        <a href="README.fa.md">فارسی</a> ·
        <a href="README.he.md">עברית</a> ·
        <strong>简体中文</strong> ·
        <a href="README.zh-TW.md">繁體中文</a> ·
        <a href="README.ja.md">日本語</a> ·
        <a href="README.ko.md">한국어</a>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="njMule 桌面应用的传输界面：按标签筛选的下载列表，显示进度、速度、来源、状态和剩余大小；首个下载项已展开查看来源，每个来源配有表示活动状态的彩色圆点以及已知国家/地区的国旗与代码" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## 简介

njMule 支持 eD2K 和 Kad 2，可与现有的 eMule 网络（包括服务器、Kad 节点和其他客户端）无缝互通。单个引擎即可驱动全部形态：

- 🖥️ **桌面应用**：支持 Windows、macOS 与 Linux，内置 36 种语言，提供浅色、深色与高对比度主题；
- 🌍 **一致的 Web 界面**：支持密码保护及只读访客账号；
- ⚙️ **无界面（headless）引擎**：提供命令行、JSON 远程控制 API 及其事件流，适用于服务器、NAS、Docker 与脚本自动化；
- 📥 **导入 eMule 配置**：始终以只读方式读取，可导入服务器、联系人、已知与共享文件、偏好设置，并可按需导入身份及积分和未完成的下载。

njMule 以原生 Rust 可执行文件形式发布：**无需安装任何运行时环境**。网络功能包括协议混淆、IPv6、防火墙后客户端之间经由 uTP 或 QUIC 的连接、UPnP、NAT-PMP 与 PCP、SOCKS 和 HTTP 代理、绑定 VPN 网络接口以及 IP 过滤。完整清单请查看[功能导览](https://njmule.github.io/njMule/docs/features)。

## 下载

所有安装包均发布在 **[最新发行版](https://github.com/njMule/njMule/releases/latest)**（同时镜像至 [SourceForge](https://sourceforge.net/projects/njmule/)），附带校验和、minisign 签名与软件物料清单（SBOM）；Docker 镜像发布在 **[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**。

| 系统 | 安装包 | 安装指南 |
|---|---|---|
| 🪟 Windows（x64；arm64 通过模拟运行） | `.msi` 安装程序、[WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule)、[Scoop](https://github.com/njMule/scoop-bucket)、`.zip` 压缩包 | [在 Windows 上安装](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+（Apple 芯片） | `.dmg` 磁盘映像、[Homebrew](https://github.com/njMule/homebrew-tap) | [在 macOS 上安装](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux（x64、arm64） | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/)（Flatpak）、[AUR](https://aur.archlinux.org/packages/njmule-bin)（Arch Linux）、`.deb`、`.rpm`、`.flatpak`、`.tar.xz`、静态无界面 `.tar.xz` | [在 Linux 上安装](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker（amd64、arm64） | `ghcr.io/njmule/njmule`、[Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [使用 Docker 安装](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7（x86_64、aarch64） | `.spk` 套件 | [在群晖 Synology 上安装](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

安装完成后可按[首次启动指南](https://njmule.github.io/njMule/docs/getting-started/first-run)进行配置，也可按需[校验下载文件](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)。可执行文件目前尚未进行代码签名：Windows SmartScreen 和 macOS Gatekeeper 会首次弹出确认提示。

### 使用 Docker 快速启动

将 Web 界面密码写入文件，然后启动容器：

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Web 界面在宿主机的 4711 端口提供服务：使用该密码登录后即可打开首次启动向导。[Docker 指南](https://njmule.github.io/njMule/docs/getting-started/install-docker)还介绍了挂载已完成下载目录、Docker Compose 配置及镜像标签。

## 文档

**[njMule 文档](https://njmule.github.io/njMule/)**（英文）涵盖了所有内容：

- **[用户指南](https://njmule.github.io/njMule/docs/intro)**：安装、从 eMule 导入、桌面应用的每个界面与选项、Web 界面与反向代理、无界面运行、系统服务与命令行、网络配置、个人数据、更新、故障排除与常见问题。
- **[开发者指南](https://njmule.github.io/njMule/developer)**：从源码构建、测试、原生二进制、打包、翻译、发布以及[远程控制 API](https://njmule.github.io/njMule/developer/api) 参考。

文档源文件位于 [`website/`](../website)；其文字内容采用 CC BY-SA 4.0 许可。

## 从源码构建

安装 [rustup](https://rustup.rs/)（首次使用时会自动安装锁定的 Rust 工具链）和 Node.js 24（用于 Vue 界面和 Tauri CLI）：

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # 测试 Rust 引擎
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # 命令行帮助
cargo xtask ui                                                      # 构建并测试界面
cargo xtask desktop-shell                                           # 桌面端窗口
```

[Building njMule](https://njmule.github.io/njMule/developer/building) 说明了前置依赖、发布构建和打包流程。

## 参与贡献

欢迎参与贡献：请阅读 [CONTRIBUTING.md](../CONTRIBUTING.md)（Conventional Commits、签名提交 `Signed-off-by`、代码风格、向受保护的 `main` 分支通过 squash 合并 PR）以及[行为准则](../CODE_OF_CONDUCT.md)。报告安全漏洞请参阅 [SECURITY.md](../SECURITY.md)。

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## 支持项目

如果 njMule 对你有帮助，欢迎支持其持续开发：

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## 许可证

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule 是自由软件：你可以依据自由软件基金会发布的 [GNU 通用公共许可证](../LICENSE) 第 3 版或（由你选择的）任何更高版本的条款重新分发和/或修改本软件。发布本软件旨在发挥作用，但**不提供任何担保**；详情请参阅许可证文本。第三方组件及对 eMule 的署名列于 [NOTICE](../NOTICE)；本项目遵循 [REUSE](https://reuse.software) 规范。

njMule 是受 [eMule](https://www.emule-project.net)（GPL-2.0-or-later）启发并衍生而来的独立重新实现，与 eMule 项目无隶属关系，也未获其背书。

## 致谢

衷心感谢 eMule 团队以及二十多年来为 [eMule](https://www.emule-project.net) 做出贡献的所有人：正是他们的客户端让 eD2K 和 Kad 网络得以延续，也正是其开源代码让 njMule 成为可能。
