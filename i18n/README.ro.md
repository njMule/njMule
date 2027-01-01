<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Sigla njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — un client modern, cu sursă deschisă, pentru rețelele de
    partajare de fișiere eD2K și Kad, compatibil cu eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Ultima versiune" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Starea compilării" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Poarta de calitate SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Acoperirea testelor SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licență: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentație" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentație</a> ·
    <a href="#descărcare">Descărcare</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funcționalități</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Video demonstrativ</a> ·
    <a href="https://njmule.github.io/njMule/developer">Dezvoltatori</a> ·
    <a href="../CHANGELOG.md">Jurnal de modificări</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Română</strong> — Alte limbi (36)</summary>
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
        <strong>Română</strong> ·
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
        <img alt="Transferurile din aplicația desktop njMule: descărcările cu progres, viteză, surse, stare și cantitate rămasă, filtrate prin etichete, prima fiind deschisă pe sursele sale, fiecare cu un punct colorat care indică activitatea și, atunci când este cunoscut, steagul și codul țării" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Prezentare generală

njMule acceptă eD2K și Kad 2, astfel încât funcționează cu rețeaua eMule existentă: serverele,
nodurile Kad și clienții săi. Un singur motor le pune pe toate în mișcare:

- 🖥️ **O aplicație desktop** pentru Windows, macOS și Linux, în 36 de limbi, cu teme deschisă,
  întunecată și cu contrast ridicat;
- 🌍 **aceeași interfață pe web**, protejată cu parolă, cu acces de oaspete doar pentru citire;
- ⚙️ **un motor headless** cu linie de comandă, API JSON de control la distanță și flux de
  evenimente, pentru servere, NAS, Docker și scripturi;
- 📥 **importul unui profil eMule**, întotdeauna doar pentru citire: servere, contacte, fișiere
  cunoscute și partajate, preferințe și, la cerere, identitatea cu creditele sale și descărcările
  neterminate.

Se distribuie ca executabile native în Rust: **nu necesită instalarea niciunui runtime**. Partea de
rețea include ofuscare de protocol, IPv6, conexiuni între clienți aflați în spatele unui firewall
prin uTP sau QUIC, UPnP, NAT-PMP și PCP, proxy-uri SOCKS și HTTP, legarea la o interfață VPN și
filtre IP. [Prezentarea funcționalităților](https://njmule.github.io/njMule/docs/features) conține
lista completă.

## Descărcare

Fiecare pachet se află în **[ultima versiune](https://github.com/njMule/njMule/releases/latest)**
(cu oglindă pe [SourceForge](https://sourceforge.net/projects/njmule/)), cu sume de verificare,
semnătură minisign și listă de componente software (SBOM); imaginea Docker se găsește pe
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistem | Pachete | Ghid |
|---|---|---|
| 🪟 Windows (x64; arm64 prin emulare) | program de instalare `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), arhivă `.zip` | [Instalare pe Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | imagine de disc `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalare pe macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` static headless | [Instalare pe Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalare cu Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | pachet `.spk` | [Instalare pe Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Apoi urmează [prima pornire](https://njmule.github.io/njMule/docs/getting-started/first-run) și,
dacă dorești, [verifică descărcarea](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Executabilele nu sunt încă semnate cu certificat de cod: Windows SmartScreen și macOS Gatekeeper
vor cere confirmare o singură dată.

### Pornire rapidă cu Docker

Scrie o parolă pentru interfața web într-un fișier, apoi pornește containerul:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Interfața web răspunde pe portul 4711 al gazdei: autentifică-te cu acea parolă și se va deschide
asistentul de primă pornire. [Ghidul Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
adaugă un folder pentru descărcările finalizate, Docker Compose și etichetele imaginii.

## Documentație

**[Documentația njMule](https://njmule.github.io/njMule/)** (în limba engleză) acoperă totul:

- **[Ghidul utilizatorului](https://njmule.github.io/njMule/docs/intro)**: instalare, import din
  eMule, fiecare ecran și opțiune din aplicația desktop, interfața web și proxy-uri inverse,
  utilizare headless, servicii și linia de comandă, rețea, datele tale, actualizări, depanare și
  întrebări frecvente.
- **[Ghidul dezvoltatorului](https://njmule.github.io/njMule/developer)**: compilare din surse,
  teste, binare native, împachetare, traduceri, lansări și referința
  [API-ului de control la distanță](https://njmule.github.io/njMule/developer/api).

Sursele documentației se află în [`website/`](../website); textul acesteia este sub licență
CC BY-SA 4.0.

## Compilare din surse

Cu [rustup](https://rustup.rs/) (care instalează la prima utilizare setul de instrumente Rust fixat)
și Node.js 24 (pentru interfața Vue și Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testează motorul Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # linia de comandă
cargo xtask ui                                                      # compilează și testează interfața
cargo xtask desktop-shell                                           # fereastra desktop
```

[Building njMule](https://njmule.github.io/njMule/developer/building) explică cerințele prealabile,
compilările de lansare și împachetarea.

## Contribuții

Contribuțiile sunt binevenite: citește [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
commit-uri semnate, stil de cod, pull request-uri integrate prin squash în ramura protejată `main`)
și [Codul de conduită](../CODE_OF_CONDUCT.md). Pentru a raporta o vulnerabilitate, consultă
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Susține proiectul

Dacă njMule îți este util, îi poți susține dezvoltarea:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licență

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule este software liber: îl poți redistribui și/sau modifica în condițiile
[GNU General Public License](../LICENSE) publicate de Free Software Foundation, fie versiunea 3 a
licenței, fie (la alegerea ta) orice versiune ulterioară. Este distribuit în speranța că va fi util,
dar **FĂRĂ NICIO GARANȚIE**; consultă licența pentru detalii. Componentele terțe și atribuirea către
eMule sunt listate în [NOTICE](../NOTICE); proiectul respectă specificația
[REUSE](https://reuse.software).

njMule este o reimplementare independentă inspirată și derivată din
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Nu este afiliat cu proiectul eMule și nu
este aprobat de acesta.

## Mulțumiri

Multe mulțumiri echipei eMule și tuturor celor care au contribuit la
[eMule](https://www.emule-project.net) timp de peste douăzeci de ani: clientul lor menține vii
rețelele eD2K și Kad, iar codul său cu sursă deschisă a făcut posibil njMule.
