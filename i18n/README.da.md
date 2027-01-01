<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule-logo" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — en moderne, open source-klient til fildelingsnetværkene eD2K
    og Kad, kompatibel med eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Seneste udgivelse" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Byggestatus" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud kvalitetsport" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud testdækning" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licens: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentation" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentation</a> ·
    <a href="#download">Download</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funktioner</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demovideo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Udviklere</a> ·
    <a href="../CHANGELOG.md">Ændringslog</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Dansk</strong> — Andre sprog (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <strong>Dansk</strong> ·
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
        <a href="README.ko.md">한국어</a>
    </p>
</details>
</div>

<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="../.github/assets/njmule-transfers-dark.png">
        <img alt="Overførslerne i njMule-skrivebordsappen: downloads med fremgang, hastighed, kilder, status og resterende tid, filtreret med chips, hvor den første er udvidet til sine kilder, hver med en farvet prik for status og, når det kendes, landets flag og kode" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Overblik

njMule understøtter eD2K og Kad 2, så den fungerer med det eksisterende eMule-netværk: dets
servere, Kad-knuder og klienter. Én motor driver det hele:

- 🖥️ **En skrivebordsapp** til Windows, macOS og Linux på 36 sprog med lyst, mørkt og højkontrast-tema;
- 🌍 **den samme grænseflade på nettet**, bag en adgangskode, med skrivebeskyttet gæsteadgang;
- ⚙️ **en headless-motor** med kommandolinje, JSON-fjernstyrings-API og hændelsesstrøm til servere,
  NAS, Docker og scripts;
- 📥 **import af en eMule-profil**, udelukkende skrivebeskyttet: servere, kontakter, kendte og delte
  filer, indstillinger samt efter ønske identiteten med kreditter og ufærdige downloads.

Den leveres som native Rust-eksekverbare filer: **ingen runtime at installere**. Netværksdelen
omfatter protokolobfuskering, IPv6, forbindelser mellem klienter bag firewall over uTP eller QUIC,
UPnP, NAT-PMP og PCP, SOCKS- og HTTP-proxyer, binding til en VPN-grænseflade samt IP-filtre.
[Funktionsoversigten](https://njmule.github.io/njMule/docs/features) indeholder den fulde liste.

## Download

Alle pakker findes i den **[seneste udgivelse](https://github.com/njMule/njMule/releases/latest)**
(spejlet på [SourceForge](https://sourceforge.net/projects/njmule/)), med kontrolsummer,
minisign-signatur og SBOM; Docker-billedet findes på
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| System | Pakker | Vejledning |
|---|---|---|
| 🪟 Windows (x64; arm64 via emulering) | `.msi`-installationsprogram, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip`-arkiv | [Installer på Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg`-diskbillede, [Homebrew](https://github.com/njMule/homebrew-tap) | [Installer på macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statisk headless `.tar.xz` | [Installer på Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Installer med Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk`-pakke | [Installer på Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Følg derefter [første start](https://njmule.github.io/njMule/docs/getting-started/first-run), og
[tjek dit download](https://njmule.github.io/njMule/docs/getting-started/verify-downloads) hvis du
ønsker det. De eksekverbare filer er endnu ikke kodesignerede: Windows SmartScreen og macOS
Gatekeeper spørger én gang.

### Hurtig start med Docker

Skriv en adgangskode til webgrænsefladen i en fil, og start containeren:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Webgrænsefladen svarer på værtsport 4711: log ind med den adgangskode, hvorefter første start
åbner. [Docker-vejledningen](https://njmule.github.io/njMule/docs/getting-started/install-docker)
tilføjer en mappe til færdige downloads, Docker Compose og billedets tags.

## Dokumentation

**[njMule-dokumentationen](https://njmule.github.io/njMule/)** (på engelsk) dækker alt:

- **[Brugervejledning](https://njmule.github.io/njMule/docs/intro)**: installation, import fra eMule,
  hvert skærmbillede og indstilling i skrivebordsappen, webgrænseflade og reverse proxies, headless-brug,
  tjenester og kommandolinje, netværk, dine data, opdateringer, fejlfinding og FAQ.
- **[Udviklervejledning](https://njmule.github.io/njMule/developer)**: byg fra kildekode, tests,
  native binære filer, pakning, oversættelser, udgivelser og reference til
  [fjernstyrings-API'et](https://njmule.github.io/njMule/developer/api).

Dokumentationens kilder ligger i [`website/`](../website); teksten er under CC BY-SA 4.0.

## Byg fra kildekode

Med [rustup](https://rustup.rs/) (som installerer den fastlåste Rust-toolchain ved første brug) og
Node.js 24 (til Vue-grænsefladen og Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # test Rust-motoren
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # kommandolinjen
cargo xtask ui                                                      # byg og test grænsefladen
cargo xtask desktop-shell                                           # skrivebordsvinduet
```

[Building njMule](https://njmule.github.io/njMule/developer/building) forklarer forudsætninger,
release-builds og pakning.

## Bidrag

Bidrag er velkomne: læs [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits, signerede
commits, kodestil, squash-mergede pull requests til en beskyttet `main`-gren) og
[Adfærdskodeks](../CODE_OF_CONDUCT.md). Se [SECURITY.md](../SECURITY.md) for at rapportere en
sårbarhed.

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Støt projektet

Hvis njMule er nyttig for dig, kan du støtte udviklingen:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licens

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule er fri software: du kan videredistribuere den og/eller ændre den under vilkårene i
[GNU General Public License](../LICENSE) udgivet af Free Software Foundation, enten version 3 af
licensen eller (efter eget valg) enhver senere version. Den distribueres i håb om, at den vil være
nyttig, men **UDEN NOGEN GARANTI**; se licensen for detaljer. Tredjepartskomponenter og
kreditering til eMule findes i [NOTICE](../NOTICE); projektet følger
[REUSE](https://reuse.software)-specifikationen.

njMule er en uafhængig genimplementering inspireret af og afledt af
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Den er ikke tilknyttet eller godkendt af
eMule-projektet.

## Anerkendelser

Mange tak til eMule-holdet og alle, der har bidraget til [eMule](https://www.emule-project.net) i
mere end tyve år: deres klient holder eD2K- og Kad-netværkene i live, og dens open source-kode
gjorde njMule mulig.
