<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logotip njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — sodoben odprtokodni odjemalec za omrežji za izmenjavo datotek
    eD2K in Kad, združljiv z eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Zadnja izdaja" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Stanje gradnje" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Vrata kakovosti SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Pokritost kode SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licenca: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentacija" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentacija</a> ·
    <a href="#prenos">Prenos</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funkcije</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Predstavitveni video</a> ·
    <a href="https://njmule.github.io/njMule/developer">Razvijalci</a> ·
    <a href="../CHANGELOG.md">Dnevnik sprememb</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Slovenščina</strong> — Drugi jeziki (36)</summary>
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
        <strong>Slovenščina</strong> ·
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
        <img alt="Prenosi v namizni aplikaciji njMule: prenosi z napredkom, hitrostjo, viri, stanjem in preostankom, filtrirani z značkami, pri čemer je prvi razširjen na svoje vire, vsak z barvno piko za stanje ter zastavo in kodo države, ko sta znani" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Pregled

njMule podpira eD2K in Kad 2, zato deluje z obstoječim omrežjem eMule: njegovimi strežniki,
vozlišči Kad in odjemalci. Vse poganja en sam pogon:

- 🖥️ **Namizna aplikacija** za Windows, macOS in Linux, v 36 jezikih, s svetlo, temno in visoko
  kontrastno temo;
- 🌍 **isti vmesnik na spletu**, zaščiten z geslom, z računom gosta samo za branje;
- ⚙️ **pogon brez grafičnega vmesnika (headless)** z ukazno vrstico, JSON API-jem za daljinsko
  upravljanje in tokom dogodkov za strežnike, NAS, Docker in skripte;
- 📥 **uvoz profila eMule**, vedno izključno za branje: strežniki, stiki, znane in deljene
  datoteke, nastavitve ter po želji identiteta s krediti in nedokončani prenosi.

Dobavljen je kot domorodne izvršljive datoteke v jeziku Rust: **brez nameščanja dodatnega
izvajalnega okolja**. Omrežni del vključuje zakrivanje protokola, IPv6, povezave med odjemalci za
požarnim zidom prek uTP ali QUIC, UPnP, NAT-PMP in PCP, posredniške strežnike SOCKS in HTTP,
vezavo na vmesnik VPN in filtre IP. Celoten seznam ponuja
[pregled funkcij](https://njmule.github.io/njMule/docs/features).

## Prenos

Vsi paketi so na voljo v **[zadnji izdaji](https://github.com/njMule/njMule/releases/latest)** (z
zrcalom na [SourceForge](https://sourceforge.net/projects/njmule/)), z nadzornimi vsotami,
podpisom minisign in seznamom komponent (SBOM); slika Docker je v
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistem | Paketi | Vodnik |
|---|---|---|
| 🪟 Windows (x64; arm64 prek emulacije) | namestilnik `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), arhiv `.zip` | [Namestitev na Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | slika diska `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Namestitev na macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statični headless `.tar.xz` | [Namestitev na Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Namestitev z Dockerjem](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | paket `.spk` | [Namestitev na Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Nato sledite [prvemu zagonu](https://njmule.github.io/njMule/docs/getting-started/first-run) in po
želji [preverite svoj prenos](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Izvršljive datoteke še niso digitalno podpisane: Windows SmartScreen in macOS Gatekeeper bosta
enkrat prosila za potrditev.

### Hiter začetek z Dockerjem

Zapišite geslo za spletni vmesnik v datoteko in zaženite vsebnik:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Spletni vmesnik odgovarja na vratih 4711 gostitelja: prijavite se s tem geslom in odprl se bo
čarovnik za prvi zagon. [Vodnik za Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
dodaja mapo za dokončane prenose, Docker Compose in oznake slike.

## Dokumentacija

**[Dokumentacija njMule](https://njmule.github.io/njMule/)** (v angleščini) pokriva vse:

- **[Uporabniški priročnik](https://njmule.github.io/njMule/docs/intro)**: namestitev, uvoz iz
  eMule, vsak zaslon in možnost namizne aplikacije, spletni vmesnik in povratni posredniki,
  uporaba brez grafičnega vmesnika, storitve in ukazna vrstica, omrežje, vaši podatki, posodobitve,
  odpravljanje težav in pogosta vprašanja.
- **[Razvijalski priročnik](https://njmule.github.io/njMule/developer)**: gradnja iz izvorne kode,
  testi, domorodne binarne datoteke, pakiranje, prevodi, izdaje in referenca
  [API-ja za daljinsko upravljanje](https://njmule.github.io/njMule/developer/api).

Izvorne datoteke dokumentacije so v [`website/`](../website); njeno besedilo je pod licenco
CC BY-SA 4.0.

## Gradnja iz izvorne kode

Z orodjem [rustup](https://rustup.rs/) (ki ob prvi uporabi namesti pripeto orodno verigo Rust) in
Node.js 24 (za vmesnik Vue in Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # preizkus pogona Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # ukazna vrstica
cargo xtask ui                                                      # gradnja in testi vmesnika
cargo xtask desktop-shell                                           # namizno okno
```

[Building njMule](https://njmule.github.io/njMule/developer/building) pojasnjuje zahteve, izdajne
gradnje in pakiranje.

## Prispevanje

Prispevki so dobrodošli: preberite [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
podpisani commiti, slog kode, squash-merge pull zahteve v zaščiteno vejo `main`) in
[Kodeks ravnanja](../CODE_OF_CONDUCT.md). Za prijavo ranljivosti glejte [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Podprite projekt

Če vam je njMule koristen, lahko podprete njegov razvoj:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licenca

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule je prosta programska oprema: lahko jo razširjate in/ali spreminjate pod pogoji
[Splošnega dovoljenja GNU (GPL)](../LICENSE), ki ga je izdala Free Software Foundation, bodisi
različice 3 ali (po vaši izbiri) katere koli poznejše različice. Razširja se v upanju, da bo
koristna, vendar **BREZ KAKRŠNE KOLI GARANCIJE**; za podrobnosti glejte licenco. Komponente
tretjih oseb in navedba eMule so navedene v [NOTICE](../NOTICE); projekt sledi specifikaciji
[REUSE](https://reuse.software).

njMule je neodvisna ponovna izvedba, navdihnjena in izpeljana iz [eMule](https://www.emule-project.net)
(GPL-2.0-or-later). Ni povezan s projektom eMule in ga ta ne podpira.

## Zahvale

Najlepša hvala ekipi eMule in vsem, ki že več kot dvajset let prispevajo k projektu
[eMule](https://www.emule-project.net): njihov odjemalec ohranja omrežji eD2K in Kad pri življenju,
njegova odprta koda pa je omogočila nastanek njMule.
