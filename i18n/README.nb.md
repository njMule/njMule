<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule-logo" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — en moderne klient med åpen kildekode for
    fildelingsnettverkene eD2K og Kad, kompatibel med eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Siste utgivelse" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Byggestatus" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud kvalitetsport" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud testdekning" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Lisens: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentasjon" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentasjon</a> ·
    <a href="#nedlasting">Nedlasting</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funksjoner</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demovideo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Utviklere</a> ·
    <a href="../CHANGELOG.md">Endringslogg</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Norsk bokmål</strong> — Andre språk (36)</summary>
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
        <strong>Norsk bokmål</strong> ·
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
        <img alt="Overføringene i skrivebordsappen njMule: nedlastinger med fremdrift, hastighet, kilder, status og gjenstående mengde, filtrert med brikker, der den første er utvidet til kildene sine med en farget prikk for status og, når det er kjent, flagg og landskode" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Oversikt

njMule støtter eD2K og Kad 2, slik at den fungerer med det eksisterende eMule-nettverket:
serverne, Kad-nodene og klientene. Én motor driver alt:

- 🖥️ **En skrivebordsapp** for Windows, macOS og Linux på 36 språk, med lyst, mørkt og
  høykontrast-tema;
- 🌍 **det samme grensesnittet på nett**, beskyttet med passord, med skrivebeskyttet gjestetilgang;
- ⚙️ **en headless-motor** med kommandolinje, JSON-fjernstyrings-API og hendelsesstrøm for
  servere, NAS, Docker og skript;
- 📥 **import av en eMule-profil**, kun lesetilgang: servere, kontakter, kjente og delte filer,
  innstillinger og ved ønske identiteten med kreditter og uferdige nedlastinger.

Programmet leveres som native Rust-kjørbare filer: **ingen kjøretidsmiljø trenger å installeres**.
Nettverksdelen omfatter protokollobfuskering, IPv6, tilkoblinger mellom klienter bak brannmur over
uTP eller QUIC, UPnP, NAT-PMP og PCP, SOCKS- og HTTP-mellomtjenere, binding til et VPN-grensesnitt
og IP-filtre. [Funksjonsomvisningen](https://njmule.github.io/njMule/docs/features) har hele
listen.

## Nedlasting

Alle pakker ligger på **[siste utgivelse](https://github.com/njMule/njMule/releases/latest)**
(speilet på [SourceForge](https://sourceforge.net/projects/njmule/)), med sjekksummer,
minisign-signatur og programvareoversikt (SBOM); Docker-bildet ligger på
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| System | Pakker | Veiledning |
|---|---|---|
| 🪟 Windows (x64; arm64 via emulering) | `.msi`-installasjonsprogram, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip`-arkiv | [Installer på Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg`-diskbilde, [Homebrew](https://github.com/njMule/homebrew-tap) | [Installer på macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statisk headless `.tar.xz` | [Installer på Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Installer med Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk`-pakke | [Installer på Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Følg deretter [første oppstart](https://njmule.github.io/njMule/docs/getting-started/first-run), og
[kontroller nedlastingen](https://njmule.github.io/njMule/docs/getting-started/verify-downloads) om
du ønsker det. De kjørbare filene er ikke kodesignert ennå: Windows SmartScreen og macOS Gatekeeper
spør én gang.

### Hurtigstart med Docker

Skriv et passord for nettgrensesnittet i en fil og start beholderen:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Nettgrensesnittet svarer på port 4711 på verten: logg inn med det passordet, så åpnes første
oppstart. [Docker-veiledningen](https://njmule.github.io/njMule/docs/getting-started/install-docker)
legger til en mappe for ferdige nedlastinger, Docker Compose og bildets tagger.

## Dokumentasjon

**[njMule-dokumentasjonen](https://njmule.github.io/njMule/)** (på engelsk) dekker alt:

- **[Brukerveiledning](https://njmule.github.io/njMule/docs/intro)**: installasjon, import fra
  eMule, hver skjerm og hvert valg i skrivebordsappen, nettgrensesnitt og omvendte mellomtjenere,
  headless-bruk, tjenester og kommandolinje, nettverk, dataene dine, oppdateringer, feilsøking og
  OSS.
- **[Utviklerveiledning](https://njmule.github.io/njMule/developer)**: bygging fra kildekode,
  tester, native binærfiler, pakking, oversettelser, utgivelser og referanse for
  [fjernstyrings-API-et](https://njmule.github.io/njMule/developer/api).

Dokumentasjonens kildefiler ligger i [`website/`](../website); teksten er lisensiert under
CC BY-SA 4.0.

## Bygge fra kildekode

Med [rustup](https://rustup.rs/) (som installerer den låste Rust-verktøykjeden ved første bruk) og
Node.js 24 (for Vue-grensesnittet og Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # test Rust-motoren
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # kommandolinjen
cargo xtask ui                                                      # bygg og test grensesnittet
cargo xtask desktop-shell                                           # skrivebordsvinduet
```

[Building njMule](https://njmule.github.io/njMule/developer/building) forklarer forutsetninger,
utgivelsesbygg og pakking.

## Bidra

Bidrag er velkomne: les [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits, signerte
commits, kodestil, squash-mergede pull requests til en beskyttet `main`-gren) og
[Retningslinjer for oppførsel](../CODE_OF_CONDUCT.md). Se [SECURITY.md](../SECURITY.md) for å
rapportere en sårbarhet.

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Støtt prosjektet

Hvis njMule er nyttig for deg, kan du støtte utviklingen:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Lisens

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule er fri programvare: du kan videredistribuere den og/eller endre den under vilkårene i
[GNU General Public License](../LICENSE) utgitt av Free Software Foundation, enten versjon 3 av
lisensen eller (etter eget valg) en hvilken som helst nyere versjon. Den distribueres i håp om at
den vil være nyttig, men **UTEN NOEN GARANTI**; se lisensen for detaljer. Tredjepartskomponenter og
kreditering til eMule står i [NOTICE](../NOTICE); prosjektet følger
[REUSE](https://reuse.software)-spesifikasjonen.

njMule er en uavhengig nyimplementering inspirert av og avledet fra
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Den er ikke tilknyttet eller godkjent av
eMule-prosjektet.

## Takk

Mange takk til eMule-teamet og alle som har bidratt til [eMule](https://www.emule-project.net) i
over tjue år: klienten deres holder eD2K- og Kad-nettverkene i live, og dens åpne kildekode gjorde
njMule mulig.
