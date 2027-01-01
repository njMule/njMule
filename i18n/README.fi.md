<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule-logo" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — moderni avoimen lähdekoodin asiakasohjelma eD2K- ja
    Kad-tiedostonjakoverkkoihin, yhteensopiva eMulen kanssa.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Uusin julkaisu" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Käännöksen tila" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud -laatuportti" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud -testikattavuus" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Lisenssi: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentaatio" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentaatio</a> ·
    <a href="#lataus">Lataus</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Ominaisuudet</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demovideo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Kehittäjille</a> ·
    <a href="../CHANGELOG.md">Muutosloki</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Suomi</strong> — Muut kielet (36)</summary>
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
        <strong>Suomi</strong> ·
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
        <img alt="njMule-työpöytäsovelluksen siirrot: lataukset edistymisen, nopeuden, lähteiden, tilan ja jäljellä olevan määrän kanssa tunnisteilla suodatettuna, ensimmäinen avattuna lähteisiinsä, joilla kullakin on värillinen piste tilalle sekä maan lippu ja koodi kun tiedossa" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Yleiskatsaus

njMule tukee eD2K- ja Kad 2 -protokollia, joten se toimii olemassa olevan eMule-verkon kanssa:
sen palvelimien, Kad-solmujen ja asiakasohjelmien kanssa. Yksi moottori pyörittää kaikkea:

- 🖥️ **Työpöytäsovellus** Windowsille, macOS:lle ja Linuxille, 36 kielellä, vaalealla, tummalla ja
  suuren kontrastin teemalla;
- 🌍 **sama käyttöliittymä selaimessa**, salasanalla suojattuna ja vain luku -vieraskäytöllä;
- ⚙️ **päätteetön (headless) moottori** komentorivillä, JSON-etähallinta-API:lla ja
  tapahtumavirralla palvelimille, NAS-laitteille, Dockeriin ja skripteihin;
- 📥 **eMule-profiilin tuonti**, aina vain luku -tilassa: palvelimet, yhteystiedot, tunnetut ja
  jaetut tiedostot, asetukset sekä pyynnöstä identiteetti krediitteineen ja keskeneräiset lataukset.

Ohjelma toimitetaan natiiveina Rust-suoritettavina: **erillistä ajonaikaista ympäristöä ei
tarvita**. Verkko-ominaisuuksiin kuuluvat protokollan häivytys, IPv6, palomuurin takaisten
asiakkaiden väliset yhteydet uTP:n tai QUIC:n yli, UPnP, NAT-PMP ja PCP, SOCKS- ja
HTTP-välityspalvelimet, sidonta VPN-liitäntään sekä IP-suodattimet. Täydellinen luettelo löytyy
[ominaisuusesittelystä](https://njmule.github.io/njMule/docs/features).

## Lataus

Kaikki paketit ovat **[uusimmassa julkaisussa](https://github.com/njMule/njMule/releases/latest)**
(peilattuna myös [SourceForgessa](https://sourceforge.net/projects/njmule/)), tarkistussummien,
minisign-allekirjoituksen ja ohjelmistoluettelon (SBOM) kanssa; Docker-kuva on
**[GitHub Container Registryssä](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Järjestelmä | Paketit | Opas |
|---|---|---|
| 🪟 Windows (x64; arm64 emuloinnilla) | `.msi`-asennusohjelma, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip`-arkisto | [Asennus Windowsille](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg`-levykuva, [Homebrew](https://github.com/njMule/homebrew-tap) | [Asennus macOS:lle](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, staattinen headless `.tar.xz` | [Asennus Linuxille](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Asennus Dockerilla](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk`-paketti | [Asennus Synologyyn](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Noudata sitten [ensimmäisen käynnistyksen](https://njmule.github.io/njMule/docs/getting-started/first-run)
ohjetta ja halutessasi [tarkista latauksesi](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Suoritettavia tiedostoja ei ole vielä koodiallekirjoitettu: Windows SmartScreen ja macOS Gatekeeper
kysyvät vahvistusta kerran.

### Pika-aloitus Dockerilla

Kirjoita verkkokäyttöliittymän salasana tiedostoon ja käynnistä kontti:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Verkkokäyttöliittymä vastaa isännän portissa 4711: kirjaudu kyseisellä salasanalla ja
käyttöönotto-ohjattu toiminto avautuu. [Docker-opas](https://njmule.github.io/njMule/docs/getting-started/install-docker)
lisää kansion valmiille latauksille, Docker Composen ja kuvan tunnisteet.

## Dokumentaatio

**[njMule-dokumentaatio](https://njmule.github.io/njMule/)** (englanniksi) kattaa kaiken:

- **[Käyttöopas](https://njmule.github.io/njMule/docs/intro)**: asennus, tuonti eMulesta, jokainen
  työpöytäsovelluksen näkymä ja asetus, verkkokäyttöliittymä ja käänteiset välityspalvelimet,
  headless-käyttö, palvelut ja komentorivi, verkko, tietosi, päivitykset, vianmääritys ja UKK.
- **[Kehittäjäopas](https://njmule.github.io/njMule/developer)**: kääntäminen lähdekoodista,
  testit, natiivit binäärit, paketointi, käännökset, julkaisut ja
  [etähallinta-API:n](https://njmule.github.io/njMule/developer/api) kuvaus.

Dokumentaation lähdetiedostot ovat hakemistossa [`website/`](../website); sen teksti on lisensoitu
CC BY-SA 4.0 -lisenssillä.

## Kääntäminen lähdekoodista

Työkaluilla [rustup](https://rustup.rs/) (joka asentaa kiinnitetyn Rust-työkaluketjun ensimmäisellä
käyttökerralla) ja Node.js 24 (Vue-käyttöliittymää ja Tauri CLI:tä varten):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testaa Rust-moottori
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # komentorivi
cargo xtask ui                                                      # käännä ja testaa käyttöliittymä
cargo xtask desktop-shell                                           # työpöytäikkuna
```

[Building njMule](https://njmule.github.io/njMule/developer/building) selittää esivaatimukset,
julkaisukäännökset ja paketoinnin.

## Osallistuminen

Osallistuminen on tervetullutta: lue [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
allekirjoitetut commitit, koodityyli, squash-yhdistetyt pull requestit suojattuun `main`-haaraan)
ja [käytössäännöt](../CODE_OF_CONDUCT.md). Haavoittuvuuden ilmoittamisesta kerrotaan tiedostossa
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Tue projektia

Jos njMule on sinulle hyödyllinen, voit tukea sen kehitystä:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Lisenssi

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule on vapaa ohjelmisto: voit levittää sitä edelleen ja/tai muokata sitä Free Software
Foundationin julkaiseman [GNU General Public License](../LICENSE) -lisenssin ehtojen mukaisesti,
joko version 3 tai (valintasi mukaan) minkä tahansa uudemman version mukaisesti. Sitä levitetään
toivoen, että siitä on hyötyä, mutta **ILMAN MITÄÄN TAKUUTA**; lisätietoja on lisenssissä.
Kolmannen osapuolen komponentit ja maininta eMulesta on lueteltu tiedostossa [NOTICE](../NOTICE);
projekti noudattaa [REUSE](https://reuse.software)-määritystä.

njMule on itsenäinen uudelleentoteutus, joka on saanut inspiraationsa ja pohjautuu
[eMuleen](https://www.emule-project.net) (GPL-2.0-or-later). Se ei ole sidoksissa eMule-projektiin
eikä sen hyväksymä.

## Kiitokset

Suuri kiitos eMule-tiimille ja kaikille, jotka ovat yli kahdenkymmenen vuoden ajan kehittäneet
[eMulea](https://www.emule-project.net): heidän asiakasohjelmansa pitää eD2K- ja Kad-verkot
elossa, ja sen avoin lähdekoodi mahdollisti njMulen.
