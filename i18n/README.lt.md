<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule logotipas" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — modernus atvirojo kodo klientas eD2K ir Kad failų dalijimosi
    tinklams, suderinamas su eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Naujausia versija" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Kūrimo būsena" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud kokybės vartai" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud testų aprėptis" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licencija: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentacija" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentacija</a> ·
    <a href="#atsisiuntimas">Atsisiuntimas</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funkcijos</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demonstracinis vaizdo įrašas</a> ·
    <a href="https://njmule.github.io/njMule/developer">Kūrėjams</a> ·
    <a href="../CHANGELOG.md">Pakeitimų žurnalas</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Lietuvių</strong> — Kitos kalbos (36)</summary>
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
        <strong>Lietuvių</strong> ·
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
        <img alt="Darbalaukio programos njMule perdavimai: atsisiuntimai su eiga, greičiu, šaltiniais, būsena ir likučiu, filtruojami žymėmis; pirmasis išskleistas į šaltinius, kurių kiekvienas turi spalvotą tašką, rodantį veiksmą, ir, jei žinoma, šalies vėliavą bei kodą" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Apžvalga

njMule palaiko eD2K ir Kad 2, todėl veikia esamame eMule tinkle: su jo serveriais, Kad mazgais ir
klientais. Viską valdo vienas variklis:

- 🖥️ **Darbalaukio programa** Windows, macOS ir Linux sistemoms, 36 kalbomis, su šviesia, tamsia ir
  didelio kontrasto temomis;
- 🌍 **ta pati sąsaja žiniatinklyje**, apsaugota slaptažodžiu, su tik skaitymui skirta svečio
  prieiga;
- ⚙️ **variklis be grafinės sąsajos (headless)** su komandų eilute, JSON nuotolinio valdymo API ir
  įvykių srautu serveriams, NAS, Docker ir scenarijams;
- 📥 **eMule profilio importas**, visada tik skaitymo režimu: serveriai, kontaktai, žinomi ir
  bendrinami failai, nuostatos, o pageidaujant — ir tapatybė su kreditais bei nebaigti atsisiuntimai.

Programa platinama kaip natyvūs Rust vykdomieji failai: **nereikia diegti jokios vykdymo aplinkos**.
Tinklo funkcijos apima protokolo maskavimą, IPv6, ryšį tarp už užkardos esančių klientų per uTP ar
QUIC, UPnP, NAT-PMP ir PCP, SOCKS bei HTTP tarpinius serverius, susiejimą su VPN sąsaja ir IP
filtrus. Visas sąrašas pateikiamas [funkcijų apžvalgoje](https://njmule.github.io/njMule/docs/features).

## Atsisiuntimas

Visi paketai yra **[naujausioje versijoje](https://github.com/njMule/njMule/releases/latest)**
(taip pat atspindėti [SourceForge](https://sourceforge.net/projects/njmule/)), kartu su kontrolinėmis
sumomis, minisign parašu ir programinės įrangos sudėties aprašu (SBOM); Docker atvaizdas yra
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistema | Paketai | Vadovas |
|---|---|---|
| 🪟 Windows (x64; arm64 per emuliaciją) | `.msi` diegimo programa, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip` archyvas | [Diegimas Windows sistemoje](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg` disko atvaizdas, [Homebrew](https://github.com/njMule/homebrew-tap) | [Diegimas macOS sistemoje](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statinis headless `.tar.xz` | [Diegimas Linux sistemoje](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Diegimas su Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk` paketas | [Diegimas Synology sistemoje](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Toliau vadovaukitės [pirmojo paleidimo](https://njmule.github.io/njMule/docs/getting-started/first-run)
instrukcijomis ir, jei norite, [patikrinkite atsisiuntimą](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Vykdomieji failai dar nėra pasirašyti kodo sertifikatu: Windows SmartScreen ir macOS Gatekeeper
vieną kartą paprašys patvirtinimo.

### Greita pradžia su Docker

Įrašykite žiniatinklio sąsajos slaptažodį į failą ir paleiskite konteinerį:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Žiniatinklio sąsaja pasiekiama 4711 pagrindinio kompiuterio prievadu: prisijunkite šiuo slaptažodžiu
ir atsivers pirmojo paleidimo vedlys. [Docker vadovas](https://njmule.github.io/njMule/docs/getting-started/install-docker)
paaiškina, kaip pridėti aplanką baigtiems atsisiuntimams, Docker Compose ir atvaizdo žymes.

## Dokumentacija

**[njMule dokumentacija](https://njmule.github.io/njMule/)** (anglų kalba) apima viską:

- **[Naudotojo vadovas](https://njmule.github.io/njMule/docs/intro)**: diegimas, importavimas iš
  eMule, kiekvienas darbalaukio programos langas ir parinktis, žiniatinklio sąsaja ir atvirkštiniai
  tarpiniai serveriai, headless naudojimas, tarnybos ir komandų eilutė, tinklas, jūsų duomenys,
  atnaujinimai, trikčių šalinimas ir DUK.
- **[Kūrėjo vadovas](https://njmule.github.io/njMule/developer)**: kompiliavimas iš pradinio kodo,
  testai, natyvūs dvejetainiai failai, pakavimas, vertimai, leidimai ir
  [nuotolinio valdymo API](https://njmule.github.io/njMule/developer/api) žinynas.

Dokumentacijos šaltiniai yra aplanke [`website/`](../website); jos tekstui taikoma CC BY-SA 4.0
licencija.

## Kompiliavimas iš pradinio kodo

Su [rustup](https://rustup.rs/) (kuris pirmą kartą naudojant įdiegia fiksuotą Rust įrankių rinkinį)
ir Node.js 24 (Vue sąsajai ir Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testuoti Rust variklį
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # komandų eilutė
cargo xtask ui                                                      # sukurti ir testuoti sąsają
cargo xtask desktop-shell                                           # darbalaukio langas
```

[Building njMule](https://njmule.github.io/njMule/developer/building) paaiškina reikalavimus,
leidimo kompiliavimą ir paketų kūrimą.

## Prisidėjimas

Indėliai laukiami: perskaitykite [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
pasirašyti įsipareigojimai, kodo stilius, squash-merge pull užklausos į apsaugotą `main` šaką) ir
[Elgesio kodeksą](../CODE_OF_CONDUCT.md). Apie saugumo spragas praneškite vadovaudamiesi
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Paremkite projektą

Jei njMule jums naudingas, galite paremti jo kūrimą:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licencija

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule yra laisvoji programinė įranga: galite ją platinti ir (arba) modifikuoti pagal Free Software
Foundation paskelbtos [GNU bendrosios viešosios licencijos](../LICENSE) 3 versijos arba (savo
pasirinkimu) bet kurios vėlesnės versijos sąlygas. Ji platinama tikintis, kad bus naudinga, tačiau
**BE JOKIOS GARANTIJOS**; išsamesnę informaciją rasite licencijoje. Trečiųjų šalių komponentai ir
nuoroda į eMule nurodyti faile [NOTICE](../NOTICE); projektas laikosi [REUSE](https://reuse.software)
specifikacijos.

njMule yra nepriklausoma nauja realizacija, įkvėpta ir sukurta remiantis
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Jis nėra susijęs su eMule projektu ir
nėra jo patvirtintas.

## Padėkos

Nuoširdus ačiū eMule komandai ir visiems, daugiau nei dvidešimt metų prisidėjusiems prie
[eMule](https://www.emule-project.net): jų klientas palaiko eD2K ir Kad tinklus gyvus, o jo atvirasis
kodas leido sukurti njMule.
