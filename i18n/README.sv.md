<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule-logotyp" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — en modern klient med öppen källkod för fildelningsnätverken
    eD2K och Kad, kompatibel med eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Senaste versionen" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Byggstatus" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud kvalitetsport" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud testtäckning" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licens: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentation" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentation</a> ·
    <a href="#ladda-ner">Ladda ner</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funktioner</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demovideo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Utvecklare</a> ·
    <a href="../CHANGELOG.md">Ändringslogg</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Svenska</strong> — Andra språk (36)</summary>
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
        <strong>Svenska</strong> ·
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
        <img alt="Överföringarna i skrivbordsappen njMule: nedladdningar med förlopp, hastighet, källor, status och återstående mängd, filtrerade med brickor, med den första expanderad för att visa källorna med en färgad prick för status samt flagga och landskod när det är känt" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Översikt

njMule stöder eD2K och Kad 2 och fungerar därför med det befintliga eMule-nätverket: dess servrar,
Kad-noder och klienter. En enda motor driver allt:

- 🖥️ **En skrivbordsapp** för Windows, macOS och Linux, på 36 språk, med ljust, mörkt och
  högkontrasttema;
- 🌍 **samma gränssnitt på webben**, skyddat av lösenord, med skrivskyddat gästkonto;
- ⚙️ **en headless-motor** med kommandorad, JSON-API för fjärrstyrning och händelseström för
  servrar, NAS, Docker och skript;
- 📥 **import av en eMule-profil**, alltid endast i läsläge: servrar, kontakter, kända och delade
  filer, inställningar och på begäran identiteten med krediter och ofullständiga nedladdningar.

Den levereras som inbyggda Rust-körbara filer: **ingen körtidsmiljö att installera**. Nätverket
omfattar protokollobfuskering, IPv6, anslutningar mellan klienter bakom brandvägg över uTP eller
QUIC, UPnP, NAT-PMP och PCP, SOCKS- och HTTP-proxyservrar, bindning till ett VPN-gränssnitt samt
IP-filter. [Funktionsgenomgången](https://njmule.github.io/njMule/docs/features) har den
fullständiga listan.

## Ladda ner

Alla paket finns i den **[senaste versionen](https://github.com/njMule/njMule/releases/latest)**
(speglad på [SourceForge](https://sourceforge.net/projects/njmule/)), med kontrollsummor,
minisign-signatur och programvaruförteckning (SBOM); Docker-avbildningen finns i
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| System | Paket | Guide |
|---|---|---|
| 🪟 Windows (x64; arm64 via emulering) | `.msi`-installationsprogram, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip`-arkiv | [Installera på Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg`-skivavbild, [Homebrew](https://github.com/njMule/homebrew-tap) | [Installera på macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statisk headless `.tar.xz` | [Installera på Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Installera med Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk`-paket | [Installera på Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Följ sedan [första starten](https://njmule.github.io/njMule/docs/getting-started/first-run) och
[verifiera din nedladdning](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)
om du vill. De körbara filerna är ännu inte kodsignerade: Windows SmartScreen och macOS Gatekeeper
frågar en gång.

### Snabbstart med Docker

Skriv ett lösenord för webbgränssnittet i en fil och starta containern:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Webbgränssnittet svarar på värdens port 4711: logga in med lösenordet så öppnas guiden för första
starten. [Docker-guiden](https://njmule.github.io/njMule/docs/getting-started/install-docker)
lägger till en mapp för färdiga nedladdningar, Docker Compose och avbildningens taggar.

## Dokumentation

**[njMule-dokumentationen](https://njmule.github.io/njMule/)** (på engelska) täcker allt:

- **[Användarguide](https://njmule.github.io/njMule/docs/intro)**: installation, import från eMule,
  varje vy och alternativ i skrivbordsappen, webbgränssnitt och omvända proxyservrar,
  headless-användning, tjänster och kommandorad, nätverk, dina data, uppdateringar, felsökning och
  vanliga frågor.
- **[Utvecklarguide](https://njmule.github.io/njMule/developer)**: bygga från källkod, tester,
  inbyggda binärer, paketering, översättningar, utgåvor och referens för
  [fjärrstyrnings-API:et](https://njmule.github.io/njMule/developer/api).

Dokumentationens källfiler finns i [`website/`](../website); dess text är licensierad under
CC BY-SA 4.0.

## Bygga från källkod

Med [rustup](https://rustup.rs/) (som installerar den låsta Rust-verktygskedjan vid första
användningen) och Node.js 24 (för Vue-gränssnittet och Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testa Rust-motorn
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # kommandoraden
cargo xtask ui                                                      # bygg och testa gränssnittet
cargo xtask desktop-shell                                           # skrivbordsfönstret
```

[Building njMule](https://njmule.github.io/njMule/developer/building) förklarar förutsättningar,
utgåvebyggen och paketering.

## Bidra

Bidrag är välkomna: läs [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits, signerade
commits, kodstil, squash-sammanslagna pull requests mot en skyddad `main`-gren) och
[Uppförandekoden](../CODE_OF_CONDUCT.md). För att rapportera en sårbarhet, se
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Stöd projektet

Om njMule är användbart för dig kan du stödja utvecklingen:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licens

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule är fri programvara: du får vidaredistribuera den och/eller modifiera den enligt villkoren i
[GNU General Public License](../LICENSE) publicerad av Free Software Foundation, antingen version 3
av licensen eller (enligt ditt eget val) en senare version. Den distribueras i hopp om att den ska
vara användbar, men **UTAN NÅGON GARANTI**; se licensen för detaljer. Tredjepartskomponenter och
omnämnande av eMule finns i [NOTICE](../NOTICE); projektet följer
[REUSE](https://reuse.software)-specifikationen.

njMule är en oberoende nyimplementering inspirerad av och härledd från
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Den är inte ansluten till eller godkänd
av eMule-projektet.

## Tack

Stort tack till eMule-teamet och alla som har bidragit till [eMule](https://www.emule-project.net)
under mer än tjugo år: deras klient håller eD2K- och Kad-nätverken vid liv, och dess öppna källkod
gjorde njMule möjligt.
