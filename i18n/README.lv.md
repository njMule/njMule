<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule logotips" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — moderns atvērtā pirmkoda klients eD2K un Kad failu koplietošanas
    tīkliem, saderīgs ar eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Jaunākais laidiens" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Būvējuma statuss" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud kvalitātes vārti" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud pārklājums" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licence: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentācija" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentācija</a> ·
    <a href="#lejupielāde">Lejupielāde</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Iespējas</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demo video</a> ·
    <a href="https://njmule.github.io/njMule/developer">Izstrādātājiem</a> ·
    <a href="../CHANGELOG.md">Izmaiņu žurnāls</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Latviešu</strong> — Citas valodas (36)</summary>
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
        <strong>Latviešu</strong> ·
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
        <img alt="Darbvirsmas lietotnes njMule pārsūtījumi: lejupielādes ar progresu, ātrumu, avotiem, statusu un atlikušo apjomu, filtrētas ar birkām; pirmā ir izvērsta uz tās avotiem, katram ar krāsainu punktu, kas norāda darbību, un, ja zināms, valsts karogu un kodu" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Pārskats

njMule atbalsta eD2K un Kad 2, tāpēc tas darbojas esošajā eMule tīklā: ar tā serveriem, Kad
mezgliem un klientiem. Visu darbina viens dzinis:

- 🖥️ **Darbvirsmas lietotne** operētājsistēmām Windows, macOS un Linux 36 valodās ar gaišu, tumšu
  un augsta kontrasta motīvu;
- 🌍 **tā pati saskarne tīmeklī**, aizsargāta ar paroli, ar tikai lasāmu viesa piekļuvi;
- ⚙️ **dzinis bez grafiskās saskarnes (headless)** ar komandrindu, JSON tālvadības API un notikumu
  plūsmu serveriem, NAS, Docker un skriptiem;
- 📥 **eMule profila imports**, vienmēr tikai lasīšanas režīmā: serveri, kontakti, zināmie un
  koplietotie faili, iestatījumi un pēc pieprasījuma arī identitāte ar kredītiem un nepabeigtās
  lejupielādes.

Programma tiek izplatīta kā natīvi Rust izpildāmie faili: **nav jāinstalē izpildes vide**. Tīkla
iespējas ietver protokola obfuskāciju, IPv6, savienojumus starp klientiem aiz ugunsmūra caur uTP
vai QUIC, UPnP, NAT-PMP un PCP, SOCKS un HTTP starpniekserverus, piesaisti VPN saskarnei un IP
filtrus. Pilns saraksts pieejams [iespēju apskatā](https://njmule.github.io/njMule/docs/features).

## Lejupielāde

Visas pakotnes ir pieejamas **[jaunākajā laidienā](https://github.com/njMule/njMule/releases/latest)**
(spoguļotas arī [SourceForge](https://sourceforge.net/projects/njmule/)) ar kontrolsummām, minisign
parakstu un programmatūras sastāvdaļu sarakstu (SBOM); Docker attēls atrodas
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistēma | Pakotnes | Ceļvedis |
|---|---|---|
| 🪟 Windows (x64; arm64 ar emulāciju) | `.msi` instalētājs, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip` arhīvs | [Instalēšana Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg` diska attēls, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalēšana macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statisks headless `.tar.xz` | [Instalēšana Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalēšana ar Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk` pakotne | [Instalēšana Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Pēc tam sekojiet [pirmajai palaišanai](https://njmule.github.io/njMule/docs/getting-started/first-run)
un, ja vēlaties, [pārbaudiet lejupielādi](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Izpildāmie faili vēl nav parakstīti ar koda paraksta sertifikātu: Windows SmartScreen un macOS
Gatekeeper vienreiz pieprasīs apstiprinājumu.

### Ātrais sākums ar Docker

Ierakstiet tīmekļa saskarnes paroli failā un palaidiet konteineru:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Tīmekļa saskarne atbild uz saimniekdatora 4711. porta: piesakieties ar šo paroli, un atvērsies
pirmās palaišanas vednis. [Docker ceļvedis](https://njmule.github.io/njMule/docs/getting-started/install-docker)
pievieno mapi pabeigtajām lejupielādēm, Docker Compose un attēla birkas.

## Dokumentācija

**[njMule dokumentācija](https://njmule.github.io/njMule/)** (angļu valodā) aptver visu:

- **[Lietotāja ceļvedis](https://njmule.github.io/njMule/docs/intro)**: instalēšana, importēšana
  no eMule, katrs darbvirsmas lietotnes ekrāns un opcija, tīmekļa saskarne un reversie
  starpniekserveri, headless lietošana, pakalpojumi un komandrinda, tīkls, jūsu dati,
  atjauninājumi, problēmu novēršana un BUJ.
- **[Izstrādātāja ceļvedis](https://njmule.github.io/njMule/developer)**: būvēšana no pirmkoda,
  testi, natīvie binārie faili, pakotņu veidošana, tulkojumi, laidieni un
  [tālvadības API](https://njmule.github.io/njMule/developer/api) uzziņa.

Dokumentācijas pirmkods atrodas mapē [`website/`](../website); tās tekstam ir CC BY-SA 4.0 licence.

## Būvēšana no pirmkoda

Ar [rustup](https://rustup.rs/) (kas pirmajā lietošanas reizē instalē piesaistīto Rust rīkkopu) un
Node.js 24 (Vue saskarnei un Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # Rust dziņa testi
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # komandrinda
cargo xtask ui                                                      # saskarnes būvēšana un testi
cargo xtask desktop-shell                                           # darbvirsmas logs
```

[Building njMule](https://njmule.github.io/njMule/developer/building) skaidro priekšnosacījumus,
laidiena būvējumus un pakotņu veidošanu.

## Līdzdalība

Ieguldījumi ir laipni gaidīti: izlasiet [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
parakstīti commit ieraksti, koda stils, squash-merge pull pieprasījumi aizsargātā `main` zarā) un
[Uzvedības kodeksu](../CODE_OF_CONDUCT.md). Lai ziņotu par ievainojamību, skatiet
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Atbalsti projektu

Ja njMule jums ir noderīgs, varat atbalstīt tā izstrādi:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licence

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule ir brīvā programmatūra: jūs varat to izplatīt un/vai pārveidot saskaņā ar Free Software
Foundation publicētās [GNU Vispārējās publiskās licences](../LICENSE) 3. versijas vai (pēc savas
izvēles) jebkuras vēlākas versijas noteikumiem. Tā tiek izplatīta cerībā, ka tā būs noderīga, bet
**BEZ JEBKĀDAS GARANTIJAS**; sīkāku informāciju skatiet licencē. Trešo pušu komponenti un atsauce
uz eMule ir uzskaitīti failā [NOTICE](../NOTICE); projekts ievēro [REUSE](https://reuse.software)
specifikāciju.

njMule ir neatkarīga pārrakstīšana, ko iedvesmojis un no kura atvasināts
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Tas nav saistīts ar eMule projektu un
nav tā apstiprināts.

## Pateicības

Liels paldies eMule komandai un ikvienam, kas vairāk nekā divdesmit gadu garumā devis ieguldījumu
[eMule](https://www.emule-project.net) izstrādē: viņu klients uztur dzīvus eD2K un Kad tīklus, un
tā atvērtais pirmkods padarīja iespējamu njMule.
