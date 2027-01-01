<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule-logo" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — een moderne, open-source client voor de
    bestandsdelingsnetwerken eD2K en Kad, compatibel met eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Nieuwste versie" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Buildstatus" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud quality gate" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud testdekking" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licentie: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentatie" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentatie</a> ·
    <a href="#downloaden">Downloaden</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Functies</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demovideo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Ontwikkelaars</a> ·
    <a href="../CHANGELOG.md">Changelog</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Nederlands</strong> — Andere talen (36)</summary>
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
        <strong>Nederlands</strong> ·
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
        <a href="README.ko.md">한국어</a>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="De overdrachten in de desktopapp van njMule: downloads met voortgang, snelheid, bronnen, status en resterende gegevens, gefilterd via labels, waarbij de eerste is uitgeklapt naar de bronnen met elk een gekleurde stip voor de status en, indien bekend, de vlag en landcode" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Overzicht

njMule ondersteunt eD2K en Kad 2, waardoor het samenwerkt met het bestaande eMule-netwerk: de
servers, de Kad-knooppunten en de clients. Eén engine drijft alles aan:

- 🖥️ **Een desktopapp** voor Windows, macOS en Linux, in 36 talen, met lichte, donkere en
  hoog-contrastthema's;
- 🌍 **dezelfde interface op het web**, beveiligd met een wachtwoord, met een alleen-lezen
  gastaccount;
- ⚙️ **een headless engine** met opdrachtregel, JSON-API voor afstandsbediening en gebeurtenisstream
  voor servers, NAS, Docker en scripts;
- 📥 **het importeren van een eMule-profiel**, altijd alleen-lezen: servers, contacten, bekende en
  gedeelde bestanden, voorkeuren en op verzoek de identiteit met credits en onvoltooide downloads.

njMule wordt geleverd als native Rust-programma's: **geen runtime om te installeren**. Het
netwerkgedeelte omvat protocolobfuscatie, IPv6, verbindingen tussen clients achter een firewall via
uTP of QUIC, UPnP, NAT-PMP en PCP, SOCKS- en HTTP-proxy's, koppeling aan een VPN-interface en
IP-filters. De [functietour](https://njmule.github.io/njMule/docs/features) bevat het volledige
overzicht.

## Downloaden

Alle pakketten staan bij de **[nieuwste release](https://github.com/njMule/njMule/releases/latest)**
(gespiegeld op [SourceForge](https://sourceforge.net/projects/njmule/)), met controlegetallen,
minisign-handtekening en SBOM; de Docker-image staat op de
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Systeem | Pakketten | Handleiding |
|---|---|---|
| 🪟 Windows (x64; arm64 via emulatie) | `.msi`-installatieprogramma, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip`-archief | [Installeren op Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg`-schijfkopie, [Homebrew](https://github.com/njMule/homebrew-tap) | [Installeren op macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statische headless `.tar.xz` | [Installeren op Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Installeren met Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk`-pakket | [Installeren op Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Volg daarna de [eerste start](https://njmule.github.io/njMule/docs/getting-started/first-run) en
[controleer je download](https://njmule.github.io/njMule/docs/getting-started/verify-downloads) als
je wilt. De programma's zijn nog niet digitaal ondertekend: Windows SmartScreen en macOS Gatekeeper
vragen één keer om bevestiging.

### Snel starten met Docker

Schrijf een wachtwoord voor de webinterface naar een bestand en start de container:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

De webinterface luistert op poort 4711 van de host: log in met dat wachtwoord en de wizard voor de
eerste start wordt geopend. De [Docker-gids](https://njmule.github.io/njMule/docs/getting-started/install-docker)
voegt een map voor voltooide downloads, Docker Compose en de image-tags toe.

## Documentatie

De **[njMule-documentatie](https://njmule.github.io/njMule/)** (in het Engels) behandelt alles:

- **[Gebruikershandleiding](https://njmule.github.io/njMule/docs/intro)**: installeren, importeren
  uit eMule, elk scherm en elke optie van de desktopapp, webinterface en reverse proxy's, headless
  gebruik, services en opdrachtregel, netwerk, je gegevens, updates, probleemoplossing en FAQ.
- **[Ontwikkelaarshandleiding](https://njmule.github.io/njMule/developer)**: bouwen vanuit
  broncode, tests, native binaries, pakketten maken, vertalingen, releases en de referentie voor de
  [API voor afstandsbediening](https://njmule.github.io/njMule/developer/api).

De bronbestanden van de documentatie staan in [`website/`](../website); de tekst valt onder
CC BY-SA 4.0.

## Bouwen vanuit broncode

Met [rustup](https://rustup.rs/) (installeert bij eerste gebruik automatisch de vastgezette
Rust-toolchain) en Node.js 24 (voor de Vue-interface en Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # de Rust-engine testen
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # de opdrachtregel
cargo xtask ui                                                      # de interface bouwen en testen
cargo xtask desktop-shell                                           # het desktopvenster
```

[Building njMule](https://njmule.github.io/njMule/developer/building) legt de vereisten,
release-builds en verpakking uit.

## Bijdragen

Bijdragen zijn welkom: lees [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
ondertekende commits, codestijl, squash-merged pull requests naar een beschermde `main`-branch) en
de [Gedragscode](../CODE_OF_CONDUCT.md). Zie [SECURITY.md](../SECURITY.md) om een kwetsbaarheid te
melden.

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Steun het project

Als njMule nuttig voor je is, kun je de ontwikkeling steunen:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licentie

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule is vrije software: je kunt het herdistribueren en/of wijzigen onder de voorwaarden van de
[GNU General Public License](../LICENSE) zoals gepubliceerd door de Free Software Foundation,
hetzij versie 3 van de licentie, hetzij (naar keuze) een latere versie. Het wordt verspreid in de
hoop dat het nuttig zal zijn, maar **ZONDER ENIGE GARANTIE**; zie de licentie voor details.
Componenten van derden en de naamsvermelding van eMule staan in [NOTICE](../NOTICE); het project
volgt de [REUSE](https://reuse.software)-specificatie.

njMule is een onafhankelijke herimplementatie, geïnspireerd door en afgeleid van
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Het is niet gelieerd aan en wordt niet
onderschreven door het eMule-project.

## Dankbetuiging

Hartelijk dank aan het eMule-team en aan iedereen die al meer dan twintig jaar aan
[eMule](https://www.emule-project.net) heeft bijgedragen: hun client houdt de eD2K- en
Kad-netwerken in leven, en de open broncode maakte njMule mogelijk.
