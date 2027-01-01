<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule 로고" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — eMule과 호환되는 현대적인 오픈 소스 eD2K 및 Kad 파일 공유 네트워크 클라이언트.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="최신 릴리스" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="빌드 상태" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 품질 게이트" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud 테스트 커버리지" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="라이선스: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="문서" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">문서</a> ·
    <a href="#다운로드">다운로드</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">기능</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">데모 영상</a> ·
    <a href="https://njmule.github.io/njMule/developer">개발자</a> ·
    <a href="../CHANGELOG.md">변경 기록</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>한국어</strong> — 다른 언어 (36)</summary>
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
        <a href="README.ja.md">日本語</a> ·
        <strong>한국어</strong>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="njMule 데스크톱 앱의 전송 화면: 칩으로 필터링된 다운로드 목록(진행률, 속도, 소스, 상태 및 남은 용량 표시)과 첫 번째 항목의 확장된 소스 목록으로, 각 소스에 활동을 나타내는 색상 점과 확인된 경우 국기 및 국가 코드가 표시됨" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## 개요

njMule은 eD2K와 Kad 2를 지원하므로 기존 eMule 네트워크의 서버, Kad 노드 및 클라이언트와 호환됩니다. 하나의 엔진이 모든 기능을 구동합니다:

- 🖥️ **데스크톱 앱**: Windows, macOS, Linux용으로 36개 언어를 지원하며 라이트, 다크, 고대비 테마를 제공합니다;
- 🌍 **웹에서도 동일한 인터페이스**: 비밀번호로 보호되며 읽기 전용 게스트 계정을 지원합니다;
- ⚙️ **헤드리스(headless) 엔진**: 명령줄 인터페이스, JSON 원격 제어 API 및 이벤트 스트림을 제공해 서버, NAS, Docker 및 스크립트 환경에 적합합니다;
- 📥 **eMule 프로필 가져오기**: 항상 읽기 전용으로 동작하며 서버, 연락처, 알려진 파일과 공유 파일, 설정을 가져오고 요청 시 크레딧이 포함된 ID 및 미완료 다운로드도 가져올 수 있습니다.

네이티브 Rust 실행 파일로 배포되므로 **별도의 런타임을 설치할 필요가 없습니다**. 네트워크 기능에는 프로토콜 난독화, IPv6, 방화벽 뒤 클라이언트 간 uTP 또는 QUIC 연결, UPnP·NAT-PMP·PCP, SOCKS 및 HTTP 프록시, VPN 인터페이스 바인딩, IP 필터가 포함됩니다. 전체 목록은 [기능 둘러보기](https://njmule.github.io/njMule/docs/features)에서 확인할 수 있습니다.

## 다운로드

모든 패키지는 **[최신 릴리스](https://github.com/njMule/njMule/releases/latest)**([SourceForge](https://sourceforge.net/projects/njmule/) 미러 포함)에서 체크섬, minisign 서명, 소프트웨어 구성 명세서(SBOM)와 함께 제공됩니다. Docker 이미지는 **[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**에 게시됩니다.

| 시스템 | 패키지 | 가이드 |
|---|---|---|
| 🪟 Windows (x64; arm64는 에뮬레이션 지원) | `.msi` 설치 프로그램, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip` 아카이브 | [Windows에 설치](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple 실리콘) | `.dmg` 디스크 이미지, [Homebrew](https://github.com/njMule/homebrew-tap) | [macOS에 설치](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, 정적 헤드리스 `.tar.xz` | [Linux에 설치](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Docker로 설치](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk` 패키지 | [Synology에 설치](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

이후 [처음 시작하기](https://njmule.github.io/njMule/docs/getting-started/first-run) 가이드를 따르고, 원한다면 [다운로드 검증](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)을 진행하세요. 실행 파일에는 아직 코드 서명이 적용되지 않아 Windows SmartScreen과 macOS Gatekeeper가 최초 1회 확인을 요청합니다.

### Docker로 빠르게 시작하기

웹 인터페이스 비밀번호를 파일에 저장한 뒤 컨테이너를 시작합니다:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

웹 인터페이스는 호스트의 4711 포트에서 응답합니다. 해당 비밀번호로 로그인하면 초기 설정 마법사가 열립니다. [Docker 가이드](https://njmule.github.io/njMule/docs/getting-started/install-docker)에서 완료된 다운로드 폴더 연결, Docker Compose 및 이미지 태그를 확인할 수 있습니다.

## 문서

**[njMule 문서](https://njmule.github.io/njMule/)** (영어)에서 모든 내용을 확인할 수 있습니다:

- **[사용자 가이드](https://njmule.github.io/njMule/docs/intro)**: 설치, eMule에서 가져오기, 데스크톱 앱의 모든 화면과 옵션, 웹 인터페이스 및 리버스 프록시, 헤드리스 사용, 서비스와 명령줄, 네트워크, 데이터 관리, 업데이트, 문제 해결 및 FAQ.
- **[개발자 가이드](https://njmule.github.io/njMule/developer)**: 소스에서 빌드하기, 테스트, 네이티브 바이너리, 패키징, 번역, 릴리스 및 [원격 제어 API](https://njmule.github.io/njMule/developer/api) 레퍼런스.

문서 원본 파일은 [`website/`](../website)에 있으며, 텍스트는 CC BY-SA 4.0 라이선스로 제공됩니다.

## 소스에서 빌드하기

[rustup](https://rustup.rs/)(첫 사용 시 고정된 Rust 툴체인을 자동 설치)과 Node.js 24(Vue 인터페이스 및 Tauri CLI용)를 사용합니다:

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # Rust 엔진 테스트
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # 명령줄 도움말
cargo xtask ui                                                      # 인터페이스 빌드 및 테스트
cargo xtask desktop-shell                                           # 데스크톱 창
```

[Building njMule](https://njmule.github.io/njMule/developer/building)에서 사전 요구 사항, 릴리스 빌드 및 패키징 방법을 안내합니다.

## 기여하기

기여를 환영합니다. [CONTRIBUTING.md](../CONTRIBUTING.md)(Conventional Commits, `Signed-off-by` 서명 커밋, 코드 스타일, 보호된 `main` 브랜치로의 squash 병합 PR)와 [행동 강령](../CODE_OF_CONDUCT.md)을 읽어주세요. 보안 취약점 신고는 [SECURITY.md](../SECURITY.md)를 참고하세요.

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## 프로젝트 후원

njMule이 도움이 되었다면 개발을 후원하실 수 있습니다:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## 라이선스

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule은 자유 소프트웨어입니다. 자유 소프트웨어 재단(Free Software Foundation)이 공표한 [GNU 일반 공중 사용 허가서(GPL)](../LICENSE) 버전 3 또는(귀하의 선택에 따라) 그 이후 버전에 따라 재배포하거나 수정할 수 있습니다. 유용하게 쓰이기를 바라며 배포되지만 **어떠한 보증도 제공하지 않습니다**; 자세한 내용은 라이선스를 참조하세요. 서드파티 구성 요소와 eMule에 대한 출처 표기는 [NOTICE](../NOTICE)에 나열되어 있으며, 프로젝트는 [REUSE](https://reuse.software) 사양을 준수합니다.

njMule은 [eMule](https://www.emule-project.net)(GPL-2.0-or-later)에서 영감을 받고 파생된 독립적인 재구현입니다. eMule 프로젝트와 제휴 관계가 없으며 공식 승인을 받지 않았습니다.

## 감사의 말

20년 넘게 [eMule](https://www.emule-project.net)을 발전시켜 온 eMule 팀과 모든 기여자분들께 깊이 감사드립니다. 그들의 클라이언트가 eD2K와 Kad 네트워크를 이어왔고, 그 오픈 소스 코드 덕분에 njMule이 탄생할 수 있었습니다.
