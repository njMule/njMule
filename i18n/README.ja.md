<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule ロゴ" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — eMule と互換性のある、eD2K および Kad ファイル共有ネットワーク向けのモダンなオープンソースクライアント。
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="最新リリース" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="ビルド状態" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 品質ゲート" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud テストカバレッジ" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="ライセンス: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="ドキュメント" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">ドキュメント</a> ·
    <a href="#ダウンロード">ダウンロード</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">機能</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">デモ動画</a> ·
    <a href="https://njmule.github.io/njMule/developer">開発者向け</a> ·
    <a href="../CHANGELOG.md">変更履歴</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>日本語</strong> — その他の言語 (36)</summary>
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
        <a href="README.zh-TW.md">繁體中文</a> ·
        <strong>日本語</strong> ·
        <a href="README.ko.md">한국어</a>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="デスクトップアプリ njMule の転送画面：チップで絞り込まれたダウンロード一覧（進捗、速度、ソース数、状態、残量を表示）で、先頭の項目がソース一覧を展開しており、各ソースに活動を示す色付きドットと判明している場合は国旗および国コードが表示されています" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## 概要

njMule は eD2K と Kad 2 に対応しており、既存の eMule ネットワーク（サーバー、Kad ノード、各種クライアント）とそのまま通信できます。すべてを単一のエンジンで動作させます：

- 🖥️ **デスクトップアプリ**：Windows・macOS・Linux に対応、36 言語対応、ライト・ダーク・ハイコントラストテーマを搭載；
- 🌍 **同一の Web インターフェース**：パスワード保護に加え、読み取り専用のゲストアクセスにも対応；
- ⚙️ **ヘッドレスエンジン**：コマンドライン、JSON リモート制御 API およびイベントストリームを備え、サーバー・NAS・Docker・スクリプト用途に最適；
- 📥 **eMule プロファイルのインポート**：常に読み取り専用で読み込み。サーバー、連絡先、既知ファイルおよび共有ファイル、設定に加え、必要に応じてクレジット付きの ID や未完了ダウンロードも取り込めます。

ネイティブの Rust 実行ファイルとして配布されるため、**ランタイムのインストールは不要**です。ネットワーク機能としてプロトコル難読化、IPv6、ファイアウォール内クライアント間の uTP / QUIC 接続、UPnP・NAT-PMP・PCP、SOCKS / HTTP プロキシ、VPN インターフェースへのバインド、IP フィルターを備えています。全機能の一覧は[機能ツアー](https://njmule.github.io/njMule/docs/features)をご覧ください。

## ダウンロード

すべてのパッケージは **[最新リリース](https://github.com/njMule/njMule/releases/latest)**（[SourceForge](https://sourceforge.net/projects/njmule/) にミラーあり）から入手でき、チェックサム・minisign 署名・SBOM が付属します。Docker イメージは **[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)** で公開されています。

| システム | パッケージ | ガイド |
|---|---|---|
| 🪟 Windows（x64；arm64 はエミュレーション対応） | `.msi` インストーラー、[WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule)、[Scoop](https://github.com/njMule/scoop-bucket)、`.zip` アーカイブ | [Windows へのインストール](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+（Apple シリコン） | `.dmg` ディスクイメージ、[Homebrew](https://github.com/njMule/homebrew-tap) | [macOS へのインストール](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux（x64、arm64） | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/)（Flatpak）、[AUR](https://aur.archlinux.org/packages/njmule-bin)（Arch Linux）、`.deb`、`.rpm`、`.flatpak`、`.tar.xz`、静的ヘッドレス `.tar.xz` | [Linux へのインストール](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker（amd64、arm64） | `ghcr.io/njmule/njmule`、[Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Docker でのインストール](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7（x86_64、aarch64） | `.spk` パッケージ | [Synology へのインストール](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

その後、[初回起動](https://njmule.github.io/njMule/docs/getting-started/first-run)の手順に進み、必要に応じて[ダウンロードの検証](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)を行ってください。実行ファイルにはまだコード署名がないため、Windows SmartScreen および macOS Gatekeeper が初回のみ確認を求めます。

### Docker でのクイックスタート

Web インターフェース用のパスワードをファイルに書き込み、コンテナを起動します：

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Web インターフェースはホストのポート 4711 で応答します。設定したパスワードでログインすると初回起動ウィザードが開きます。[Docker ガイド](https://njmule.github.io/njMule/docs/getting-started/install-docker)では、完了済みダウンロード用フォルダの追加、Docker Compose、イメージタグについても説明しています。

## ドキュメント

**[njMule ドキュメント](https://njmule.github.io/njMule/)**（英語）がすべてを網羅しています：

- **[ユーザーガイド](https://njmule.github.io/njMule/docs/intro)**：インストール、eMule からのインポート、デスクトップアプリの各画面と設定、Web インターフェースとリバースプロキシ、ヘッドレス運用、サービスとコマンドライン、ネットワーク、データ管理、アップデート、トラブルシューティング、FAQ。
- **[開発者ガイド](https://njmule.github.io/njMule/developer)**：ソースからのビルド、テスト、ネイティブバイナリ、パッケージング、翻訳、リリース、および[リモート制御 API](https://njmule.github.io/njMule/developer/api) リファレンス。

ドキュメントのソースは [`website/`](../website) にあり、本文は CC BY-SA 4.0 でライセンスされています。

## ソースからのビルド

[rustup](https://rustup.rs/)（初回利用時に固定された Rust ツールチェーンを自動インストール）と Node.js 24（Vue インターフェースおよび Tauri CLI 用）があればビルドできます：

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # Rust エンジンのテスト
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # コマンドラインのヘルプ
cargo xtask ui                                                      # インターフェースのビルドとテスト
cargo xtask desktop-shell                                           # デスクトップウィンドウ
```

[Building njMule](https://njmule.github.io/njMule/developer/building) で前提条件、リリースビルド、パッケージングを詳しく説明しています。

## 貢献する

コントリビューションを歓迎します。[CONTRIBUTING.md](../CONTRIBUTING.md)（Conventional Commits、`Signed-off-by` 署名付きコミット、コードスタイル、保護された `main` ブランチへの squash マージによるプルリクエスト）および[行動規範](../CODE_OF_CONDUCT.md)をお読みください。脆弱性の報告については [SECURITY.md](../SECURITY.md) をご覧ください。

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## プロジェクトを支援する

njMule がお役に立ちましたら、開発をご支援いただけます：

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## ライセンス

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule はフリーソフトウェアです。Free Software Foundation によって公開された [GNU General Public License](../LICENSE) の第 3 版、または（あなたの選択により）それ以降の任意の版の条件のもとで、再配布および／または改変することができます。有用であることを期待して配布されますが、**完全に無保証**です。詳細はライセンス本文を参照してください。サードパーティ製コンポーネントおよび eMule への帰属表記は [NOTICE](../NOTICE) に記載されており、本プロジェクトは [REUSE](https://reuse.software) 仕様に準拠しています。

njMule は [eMule](https://www.emule-project.net)（GPL-2.0-or-later）に着想を得て派生した独立の再実装です。eMule プロジェクトとの提携や承認はありません。

## 謝辞

20 年以上にわたり [eMule](https://www.emule-project.net) を支えてきた eMule チームおよびすべての貢献者の皆様に心より感謝いたします。そのクライアントが eD2K と Kad ネットワークを生かし続け、オープンソースコードが njMule を可能にしました。
