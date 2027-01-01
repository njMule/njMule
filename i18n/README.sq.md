<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logoja e njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — një klient modern me burim të hapur për rrjetet e ndarjes së
    skedarëve eD2K dhe Kad, i pajtueshëm me eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Versioni më i fundit" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Statusi i ndërtimit" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Porta e cilësisë SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Mbulimi i testeve SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licenca: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentacioni" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentacioni</a> ·
    <a href="#shkarkimi">Shkarkimi</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Veçoritë</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Video demonstruese</a> ·
    <a href="https://njmule.github.io/njMule/developer">Zhvilluesit</a> ·
    <a href="../CHANGELOG.md">Regjistri i ndryshimeve</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Shqip</strong> — Gjuhë të tjera (36)</summary>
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
        <strong>Shqip</strong> ·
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
        <a href="README.ko.md">한국어</a>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="Transferimet në aplikacionin desktop njMule: shkarkimet me përparimin, shpejtësinë, burimet, gjendjen dhe pjesën e mbetur, të filtruara me etiketa, ku i pari është zgjeruar mbi burimet e tij, secili me një pikë me ngjyrë që tregon veprimtarinë dhe, kur dihet, flamurin dhe kodin e vendit" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Përmbledhje

njMule mbështet eD2K dhe Kad 2, kështu që punon me rrjetin ekzistues eMule: serverët, nyjet Kad
dhe klientët e tij. Një motor i vetëm drejton gjithçka:

- 🖥️ **Një aplikacion desktop** për Windows, macOS dhe Linux, në 36 gjuhë, me tema të çelët, të
  errët dhe me kontrast të lartë;
- 🌍 **e njëjta ndërfaqe në ueb**, e mbrojtur me fjalëkalim, me qasje mysafiri vetëm për lexim;
- ⚙️ **një motor headless** me vijë komandash, API JSON për kontroll në distancë dhe rrjedhë
  ngjarjesh, për serverë, NAS, Docker dhe skripte;
- 📥 **importimi i një profili eMule**, gjithmonë vetëm për lexim: serverët, kontaktet, skedarët e
  njohur dhe të ndarë, preferencat dhe, sipas kërkesës, identiteti me kreditet e tij dhe shkarkimet
  e papërfunduara.

Shpërndahet si skedarë të ekzekutueshëm nativë në Rust: **nuk kërkon instalimin e asnjë mjedisi
ekzekutimi**. Rrjeti përfshin fshehjen e protokollit, IPv6, lidhje mes klientëve pas firewall-it
përmes uTP ose QUIC, UPnP, NAT-PMP dhe PCP, proxy SOCKS dhe HTTP, lidhjen me një ndërfaqe VPN dhe
filtra IP. [Përmbledhja e veçorive](https://njmule.github.io/njMule/docs/features) përmban listën e
plotë.

## Shkarkimi

Çdo paketë gjendet në **[versionin më të fundit](https://github.com/njMule/njMule/releases/latest)**
(me kopje në [SourceForge](https://sourceforge.net/projects/njmule/)), së bashku me shumat e
kontrollit, nënshkrimin minisign dhe listën e përbërësve (SBOM); imazhi Docker gjendet në
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistemi | Paketat | Udhëzuesi |
|---|---|---|
| 🪟 Windows (x64; arm64 përmes emulimit) | instaluesi `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), arkivi `.zip` | [Instalimi në Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | imazhi i diskut `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalimi në macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` statik headless | [Instalimi në Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalimi me Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | paketa `.spk` | [Instalimi në Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Më pas ndiqni [nisjen e parë](https://njmule.github.io/njMule/docs/getting-started/first-run) dhe,
nëse dëshironi, [verifikoni shkarkimin](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Skedarët e ekzekutueshëm nuk janë nënshkruar ende me certifikatë kodi: Windows SmartScreen dhe
macOS Gatekeeper do të kërkojnë miratim një herë.

### Nisje e shpejtë me Docker

Shkruani një fjalëkalim për ndërfaqen ueb në një skedar dhe nisni kontejnerin:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Ndërfaqja ueb përgjigjet në portën 4711 të hostit: hyni me atë fjalëkalim dhe do të hapet nisja e
parë. [Udhëzuesi Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) shton
një dosje për shkarkimet e përfunduara, Docker Compose dhe etiketat e imazhit.

## Dokumentacioni

**[Dokumentacioni i njMule](https://njmule.github.io/njMule/)** (në anglisht) mbulon gjithçka:

- **[Udhëzuesi i përdoruesit](https://njmule.github.io/njMule/docs/intro)**: instalimi, importimi
  nga eMule, çdo ekran dhe opsion i aplikacionit desktop, ndërfaqja ueb dhe reverse proxy, përdorimi
  headless, shërbimet dhe vija e komandave, rrjeti, të dhënat tuaja, përditësimet, zgjidhja e
  problemeve dhe pyetjet e shpeshta.
- **[Udhëzuesi i zhvilluesit](https://njmule.github.io/njMule/developer)**: ndërtimi nga kodi
  burimor, testet, skedarët binarë nativë, paketimi, përkthimet, versionet dhe referenca e
  [API-së së kontrollit në distancë](https://njmule.github.io/njMule/developer/api).

Burimet e dokumentacionit gjenden në [`website/`](../website); teksti i tij është nën CC BY-SA 4.0.

## Ndërtimi nga kodi burimor

Me [rustup](https://rustup.rs/) (i cili instalon paketën e fiksuar Rust në përdorimin e parë) dhe
Node.js 24 (për ndërfaqen Vue dhe Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testo motorin Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # vija e komandave
cargo xtask ui                                                      # ndërto dhe testo ndërfaqen
cargo xtask desktop-shell                                           # dritarja desktop
```

[Building njMule](https://njmule.github.io/njMule/developer/building) shpjegon parakushtet,
ndërtimet për publikim dhe paketimin.

## Kontributet

Kontributet janë të mirëpritura: lexoni [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
commit-e të nënshkruara, stili i kodit, pull request-e të bashkuara me squash në degën e mbrojtur
`main`) dhe [Kodin e Sjelljes](../CODE_OF_CONDUCT.md). Për të raportuar një dobësi sigurie, shihni
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Mbështet projektin

Nëse njMule ju është i dobishëm, mund të mbështetni zhvillimin e tij:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licenca

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule është softuer i lirë: mund ta rishpërndani dhe/ose modifikoni sipas kushteve të
[GNU General Public License](../LICENSE) të publikuar nga Free Software Foundation, ose versionit 3
të Licencës ose (sipas zgjedhjes suaj) çdo versioni më të vonshëm. Shpërndahet me shpresën se do të
jetë i dobishëm, por **PA ASNJË GARANCI**; shihni Licencën për hollësi. Përbërësit e palëve të
treta dhe vlerësimi për eMule renditen në [NOTICE](../NOTICE); projekti ndjek specifikimin
[REUSE](https://reuse.software).

njMule është një riimplementim i pavarur i frymëzuar dhe i rrjedhur nga
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Nuk është i lidhur me projektin eMule dhe
nuk miratohet prej tij.

## Falënderime

Shumë faleminderit ekipit të eMule dhe të gjithëve që kanë kontribuar në
[eMule](https://www.emule-project.net) për më shumë se njëzet vjet: klienti i tyre i mban gjallë
rrjetet eD2K dhe Kad, dhe kodi i tij me burim të hapur e bëri të mundur njMule.
