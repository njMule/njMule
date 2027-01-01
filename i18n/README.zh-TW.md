<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule 標誌" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — 一款現代、開源的 eD2K 與 Kad 檔案分享網路用戶端，相容於 eMule。
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="建置狀態" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 品質閘門" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 測試覆蓋率" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="授權條款：GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="文件" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">文件</a> ·
    <a href="#下載">下載</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">功能特色</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">示範影片</a> ·
    <a href="https://njmule.github.io/njMule/developer">開發者</a> ·
    <a href="../CHANGELOG.md">變更紀錄</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>繁體中文</strong> — 其他語言 (36)</summary>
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
        <a href="README.zh-CN.md">简体中文</a> ·
        <strong>繁體中文</strong> ·
        <a href="README.ja.md">日本語</a> ·
        <a href="README.ko.md">한국어</a>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="njMule 桌面應用程式的傳輸畫面：依標籤篩選的下載清單，顯示進度、速度、來源、狀態與剩餘大小；第一個下載項目已展開來源清單，每個來源均以彩色圓點標示狀態，並在已知時顯示國旗與國家代碼" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## 概覽

njMule 支援 eD2K 與 Kad 2，可與現有的 eMule 網路（包括伺服器、Kad 節點及其他用戶端）互通。單一核心引擎即可驅動所有使用模式：

- 🖥️ **桌面應用程式**：支援 Windows、macOS 與 Linux，內建 36 種語言，提供淺色、深色與高對比佈景主題；
- 🌍 **一致的網頁介面**：具備密碼保護，並提供唯讀訪客存取；
- ⚙️ **無介面（headless）引擎**：提供命令列介面、JSON 遠端控制 API 及其事件串流，適用於伺服器、NAS、Docker 與自動化腳本；
- 📥 **匯入 eMule 設定檔**：一律以唯讀方式讀取，支援伺服器、聯絡人、已知與分享檔案、偏好設定，並可依需求匯入身分連同積分與未完成的下載。

以原生 Rust 執行檔形式發佈：**無需安裝任何執行階段環境**。網路功能包含協定混淆、IPv6、防火牆後方用戶端透過 uTP 或 QUIC 連線、UPnP、NAT-PMP 與 PCP、SOCKS 與 HTTP 代理伺服器、繫結至 VPN 網路介面以及 IP 過濾。完整清單請參閱[功能導覽](https://njmule.github.io/njMule/docs/features)。

## 下載

所有安裝套件皆發佈於 **[最新版本](https://github.com/njMule/njMule/releases/latest)**（並同步鏡像至 [SourceForge](https://sourceforge.net/projects/njmule/)），附上雜湊校驗碼、minisign 簽章與軟體物料清單（SBOM）；Docker 映像檔位於 **[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**。

| 系統 | 套件 | 安裝指南 |
|---|---|---|
| 🪟 Windows（x64；arm64 透過模擬執行） | `.msi` 安裝程式、[WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule)、[Scoop](https://github.com/njMule/scoop-bucket)、`.zip` 壓縮檔 | [在 Windows 上安裝](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+（Apple 晶片） | `.dmg` 磁碟映像、[Homebrew](https://github.com/njMule/homebrew-tap) | [在 macOS 上安裝](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux（x64、arm64） | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/)（Flatpak）、[AUR](https://aur.archlinux.org/packages/njmule-bin)（Arch Linux）、`.deb`、`.rpm`、`.flatpak`、`.tar.xz`、靜態無介面 `.tar.xz` | [在 Linux 上安裝](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker（amd64、arm64） | `ghcr.io/njmule/njmule`、[Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [使用 Docker 安裝](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7（x86_64、aarch64） | `.spk` 套件 | [在 Synology 上安裝](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

接著請參考[首次啟動](https://njmule.github.io/njMule/docs/getting-started/first-run)，並可選擇[驗證您的下載檔案](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)。執行檔目前尚未進行程式碼簽章：Windows SmartScreen 與 macOS Gatekeeper 會於初次啟動時詢問一次。

### 使用 Docker 快速開始

將網頁介面的密碼寫入檔案，然後啟動容器：

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

網頁介面會於主機的 4711 連接埠回應：使用該密碼登入即可開啟首次啟動精靈。[Docker 指南](https://njmule.github.io/njMule/docs/getting-started/install-docker)說明如何掛載已完成下載的資料夾、Docker Compose 設定以及映像檔標籤。

## 文件

**[njMule 文件](https://njmule.github.io/njMule/)**（英文）涵蓋所有細節：

- **[使用者指南](https://njmule.github.io/njMule/docs/intro)**：安裝、從 eMule 匯入、桌面應用程式的每個畫面與選項、網頁介面與反向代理、無介面模式、系統服務與命令列、網路設定、個人資料、更新、疑難排解與常見問題。
- **[開發者指南](https://njmule.github.io/njMule/developer)**：從原始碼建置、測試、原生二進位檔、封裝打包、翻譯、版本發佈與[遠端控制 API](https://njmule.github.io/njMule/developer/api) 參考文件。

文件原始碼位於 [`website/`](../website)；文字內容以 CC BY-SA 4.0 授權。

## 從原始碼建置

使用 [rustup](https://rustup.rs/)（首次使用時會自動安裝鎖定版本的 Rust 工具鏈）與 Node.js 24（供 Vue 介面與 Tauri CLI 使用）：

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # 測試 Rust 引擎
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # 命令列說明
cargo xtask ui                                                      # 建置並測試介面
cargo xtask desktop-shell                                           # 桌面視窗
```

[Building njMule](https://njmule.github.io/njMule/developer/building) 說明了前置條件、發佈建置與封裝流程。

## 參與貢獻

歡迎各種貢獻：請閱讀 [CONTRIBUTING.md](../CONTRIBUTING.md)（Conventional Commits、簽署提交 `Signed-off-by`、程式碼風格、對受保護的 `main` 分支進行 squash 合併的 pull request）與[行為準則](../CODE_OF_CONDUCT.md)。若要回報安全漏洞，請參閱 [SECURITY.md](../SECURITY.md)。

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## 支持本專案

如果 njMule 對您有幫助，您可以支持其開發：

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## 授權條款

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule 是自由軟體：您可以依照自由軟體基金會發佈的 [GNU 通用公眾授權條款](../LICENSE) 第 3 版或（依您選擇）任何後續版本的條款重新散佈及／或修改本軟體。本軟體的散佈基於希望其有所助益，但**不提供任何擔保**；詳情請參閱授權條款。第三方元件與對 eMule 的署名列於 [NOTICE](../NOTICE)；本專案遵循 [REUSE](https://reuse.software) 規範。

njMule 是受 [eMule](https://www.emule-project.net)（GPL-2.0-or-later）啟發並衍生而來的獨立重新實作，與 eMule 專案並無隸屬關係，亦未受其背書。

## 致謝

誠摯感謝 eMule 團隊以及二十多年來為 [eMule](https://www.emule-project.net) 做出貢獻的所有人：他們的用戶端維繫了 eD2K 與 Kad 網路的運作，而其開源程式碼使 njMule 得以實現。
