<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule'i logo" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — kaasaegne avatud lähtekoodiga klient failijagamisvõrkudele
    eD2K ja Kad, ühilduv eMule'iga.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Uusim väljalase" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Koostamise olek" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloudi kvaliteedivärav" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloudi testikatvus" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Litsents: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentatsioon" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentatsioon</a> ·
    <a href="#allalaadimine">Allalaadimine</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funktsioonid</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demovideo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Arendajad</a> ·
    <a href="../CHANGELOG.md">Muudatuste logi</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Eesti</strong> — Teised keeled (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <a href="README.da.md">Dansk</a> ·
        <a href="README.de.md">Deutsch</a> ·
        <strong>Eesti</strong> ·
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
        <img alt="Töölauarakenduse njMule edastused: allalaadimised koos edenemise, kiiruse, allikate, oleku ja järelejäänud mahuga, filtreerituna siltide järgi; esimene on avatud allikate vaatesse, kus värviline täpp näitab olekut ning teadaoleval juhul riigi lippu ja koodi" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Ülevaade

njMule toetab protokolle eD2K ja Kad 2 ning töötab koos olemasoleva eMule'i võrguga: selle
serverite, Kad-sõlmede ja klientidega. Kõike juhib üks mootor:

- 🖥️ **Töölauarakendus** Windowsile, macOS-ile ja Linuxile 36 keeles heleda, tumeda ja suure
  kontrastsusega teemadega;
- 🌍 **sama kasutajaliides veebis**, parooliga kaitstud ja kirjutuskaitstud külaliskontoga;
- ⚙️ **kasutajaliideseta (headless) mootor** käsurea, JSON-kaugjuhtimise API ja sündmustevooga
  serveritele, NAS-ile, Dockerile ja skriptidele;
- 📥 **eMule'i profiili import**, alati ainult lugemisõigusega: serverid, kontaktid, teadaolevad ja
  jagatud failid, eelistused ning soovi korral identiteet koos krediitide ja lõpetamata
  allalaadimistega.

Tarkvara tarnitakse natiivsete Rusti käivitatavate failidena: **täiendavat käituskeskkonda pole vaja
paigaldada**. Võrgufunktsioonide hulka kuuluvad protokolli obfuskeerimine, IPv6, tulemüüri taga
olevate klientide vahelised ühendused üle uTP või QUIC-i, UPnP, NAT-PMP ja PCP, SOCKS- ja
HTTP-puhverserverid, sidumine VPN-liidesega ning IP-filtrid. Täieliku loendi leiate
[funktsioonide ülevaatest](https://njmule.github.io/njMule/docs/features).

## Allalaadimine

Kõik paketid on saadaval **[uusimas väljalaskes](https://github.com/njMule/njMule/releases/latest)**
(peegeldatud ka [SourceForge'is](https://sourceforge.net/projects/njmule/)), koos kontrollsummade,
minisign-allkirja ja tarkvara komponentide loendiga (SBOM); Dockeri tõmmis asub
**[GitHub Container Registrys](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Süsteem | Paketid | Juhend |
|---|---|---|
| 🪟 Windows (x64; arm64 emuleerimise kaudu) | `.msi` paigaldaja, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip` arhiiv | [Paigaldamine Windowsile](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg` kettatõmmis, [Homebrew](https://github.com/njMule/homebrew-tap) | [Paigaldamine macOS-ile](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, staatiline headless `.tar.xz` | [Paigaldamine Linuxile](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Paigaldamine Dockeriga](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk` pakett | [Paigaldamine Synology'le](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Seejärel järgige [esmakäivituse juhendit](https://njmule.github.io/njMule/docs/getting-started/first-run)
ja soovi korral [kontrollige oma allalaadimist](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Käivitatavad failid pole veel koodiallkirjastatud: Windows SmartScreen ja macOS Gatekeeper küsivad
ühekordset kinnitust.

### Kiirkäivitus Dockeriga

Kirjutage veebiliidese parool faili ja käivitage konteiner:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Veebiliides vastab hosti pordis 4711: logige selle parooliga sisse ja avaneb esmakäivituse viisard.
[Dockeri juhend](https://njmule.github.io/njMule/docs/getting-started/install-docker) lisab kausta
lõpetatud allalaadimiste jaoks, Docker Compose'i ja tõmmise sildid.

## Dokumentatsioon

**[njMule'i dokumentatsioon](https://njmule.github.io/njMule/)** (inglise keeles) hõlmab kõike:

- **[Kasutusjuhend](https://njmule.github.io/njMule/docs/intro)**: paigaldamine, importimine
  eMule'ist, töölauarakenduse iga vaade ja säte, veebiliides ja pöördpuhverserverid, headless-kasutus,
  teenused ja käsurida, võrk, teie andmed, uuendused, tõrkeotsing ja KKK.
- **[Arendajajuhend](https://njmule.github.io/njMule/developer)**: lähtekoodist koostamine, testid,
  natiivsed binaarfailid, pakendamine, tõlked, väljalasked ja
  [kaugjuhtimise API](https://njmule.github.io/njMule/developer/api) dokumentatsioon.

Dokumentatsiooni lähtefailid asuvad kaustas [`website/`](../website); tekst on litsentseeritud
CC BY-SA 4.0 alusel.

## Lähtekoodist koostamine

[rustup](https://rustup.rs/) (mis paigaldab esmasel kasutusel kinnitatud Rusti tööriistakomplekti)
ja Node.js 24 abil (Vue liidese ja Tauri CLI jaoks):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # Rusti mootori testid
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # käsurida
cargo xtask ui                                                      # liidese koostamine ja testid
cargo xtask desktop-shell                                           # töölauaaken
```

[Building njMule](https://njmule.github.io/njMule/developer/building) selgitab eeltingimusi,
väljalaskekoosteid ja pakendamist.

## Panustamine

Kaastööd on teretulnud: lugege faili [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
allkirjastatud commit'id, koodistiil, squash-liidetud pull request'id kaitstud `main`-harusse) ja
[käitumisjuhendit](../CODE_OF_CONDUCT.md). Turvanõrkuse teavitamiseks vaadake faili
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Toeta projekti

Kui njMule on teile kasulik, saate toetada selle arendust:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Litsents

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule on vaba tarkvara: võite seda edasi levitada ja/või muuta Free Software Foundationi
avaldatud [GNU Üldise Avaliku Litsentsi](../LICENSE) tingimustel, kas versiooni 3 või (teie valikul)
mis tahes hilisema versiooni alusel. Seda levitatakse lootuses, et see on kasulik, kuid
**IGASUGUSE GARANTIITA**; üksikasju vaadake litsentsist. Kolmandate osapoolte komponendid ja viide
eMule'ile on loetletud failis [NOTICE](../NOTICE); projekt järgib [REUSE](https://reuse.software)
spetsifikatsiooni.

njMule on iseseisev taasrakendus, mis on inspireeritud ja tuletatud projektist
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). See ei ole eMule'i projektiga seotud
ega selle poolt heaks kiidetud.

## Tänuavaldused

Suur tänu eMule'i meeskonnale ja kõigile, kes on enam kui kahekümne aasta jooksul
[eMule'i](https://www.emule-project.net) arendamisse panustanud: nende klient hoiab eD2K ja Kadi
võrgud elus ning selle avatud lähtekood tegi njMule'i võimalikuks.
