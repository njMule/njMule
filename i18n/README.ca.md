<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logotip d'njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — un client modern i de codi obert per a les xarxes d'intercanvi
    de fitxers eD2K i Kad, compatible amb eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Última versió" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Estat de la compilació" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Porta de qualitat de SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Cobertura de SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Llicència: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentació" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentació</a> ·
    <a href="#baixada">Baixada</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funcionalitats</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Vídeo de demostració</a> ·
    <a href="https://njmule.github.io/njMule/developer">Desenvolupadors</a> ·
    <a href="../CHANGELOG.md">Historial de canvis</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Català</strong> — Altres idiomes (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <strong>Català</strong> ·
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
        <img alt="Les transferències de l'aplicació d'escriptori njMule: les baixades amb el seu progrés, velocitat, fonts, estat i el que resta, filtrades per etiquetes, amb la primera desplegada sobre les seves fonts, cadascuna amb un punt de color que indica què fa i, quan es coneix, la bandera i el codi del seu país" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Resum

njMule és compatible amb eD2K i Kad 2, de manera que funciona amb la xarxa existent d'eMule: els
seus servidors, els seus nodes Kad i els seus clients. Un sol motor ho gestiona tot:

- 🖥️ **Una aplicació d'escriptori** per a Windows, macOS i Linux, en 36 idiomes, amb temes clar,
  fosc i d'alt contrast;
- 🌍 **la mateixa interfície al web**, protegida per contrasenya, amb un usuari convidat de només
  lectura;
- ⚙️ **un motor sense interfície gràfica** amb línia d'ordres, una API JSON de control remot i el
  seu flux d'esdeveniments, per a servidors, NAS, Docker i scripts;
- 📥 **la importació d'un perfil d'eMule**, sempre en mode només lectura: servidors, contactes,
  fitxers coneguts i compartits, preferències i, si se sol·licita, la identitat amb els seus
  crèdits i les baixades inacabades.

Es distribueix com a executables natius en Rust: **no cal instal·lar cap entorn d'execució**. La
xarxa inclou ofuscació de protocol, IPv6, connexions entre clients darrere d'un tallafocs mitjançant
uTP o QUIC, UPnP, NAT-PMP i PCP, servidors intermediaris SOCKS i HTTP, vinculació a una interfície
VPN i filtres d'IP. El [recorregut de funcionalitats](https://njmule.github.io/njMule/docs/features)
en conté la llista completa.

## Baixada

Tots els paquets són a l'**[última versió](https://github.com/njMule/njMule/releases/latest)**
(amb rèplica a [SourceForge](https://sourceforge.net/projects/njmule/)), amb les sumes de
verificació, la signatura minisign i la llista de materials de programari (SBOM); la imatge Docker
és al **[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistema | Paquets | Guia |
|---|---|---|
| 🪟 Windows (x64; arm64 per emulació) | instal·lador `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), arxiu `.zip` | [Instal·lar a Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | imatge de disc `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instal·lar a macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` estàtic sense GUI | [Instal·lar a Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instal·lar amb Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | paquet `.spk` | [Instal·lar a Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Després seguiu el [primer inici](https://njmule.github.io/njMule/docs/getting-started/first-run) i,
si voleu, [verifiqueu la baixada](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Els executables encara no estan signats amb certificat de codi: Windows SmartScreen i macOS
Gatekeeper demanaran confirmació una vegada.

### Inici ràpid amb Docker

Escriviu una contrasenya per a la interfície web en un fitxer i engegueu el contenidor:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

La interfície web respon al port 4711 de l'amfitrió: inicieu sessió amb aquesta contrasenya i
s'obrirà l'assistent del primer inici. La
[guia de Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) explica com
afegir una carpeta per a les baixades completades, Docker Compose i les etiquetes de la imatge.

## Documentació

La **[documentació d'njMule](https://njmule.github.io/njMule/)** (en anglès) ho cobreix tot:

- **[Guia d'usuari](https://njmule.github.io/njMule/docs/intro)**: instal·lació, importació des
  d'eMule, cada pantalla i opció de l'aplicació d'escriptori, la interfície web i servidors
  intermediaris inversos, ús sense interfície, serveis i línia d'ordres, xarxa, dades,
  actualitzacions, resolució de problemes i preguntes freqüents.
- **[Guia de desenvolupament](https://njmule.github.io/njMule/developer)**: compilació des del codi
  font, proves, binaris natius, empaquetament, traduccions, versions i referència de l'[API de
  control remot](https://njmule.github.io/njMule/developer/api).

Les fonts de la documentació es troben a [`website/`](../website); el seu text té llicència
CC BY-SA 4.0.

## Compilar des del codi font

Amb [rustup](https://rustup.rs/) (que instal·la la cadena d'eines Rust fixada en el primer ús) i
Node.js 24 (per a la interfície Vue i la CLI de Tauri):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # prova el motor Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # la línia d'ordres
cargo xtask ui                                                      # compila i prova la interfície
cargo xtask desktop-shell                                           # la finestra d'escriptori
```

[Compilar njMule](https://njmule.github.io/njMule/developer/building) explica els requisits previs,
les compilacions de llançament i l'empaquetament.

## Contribuir

Les contribucions són benvingudes: llegiu [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional
Commits, commits signats, estil de codi, pull requests fusionades amb squash cap a una branca `main`
protegida) i el [Codi de conducta](../CODE_OF_CONDUCT.md). Per informar d'una vulnerabilitat,
consulteu [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Donar suport al projecte

Si njMule us és útil, podeu donar suport al seu desenvolupament:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Llicència

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule és programari lliure: el podeu redistribuir i/o modificar sota els termes de la
[Llicència Pública General de GNU](../LICENSE) publicada per la Free Software Foundation, ja sigui
la versió 3 de la Llicència o (a la vostra elecció) qualsevol versió posterior. Es distribueix amb
l'esperança que sigui útil, però **SENSE CAP GARANTIA**; vegeu la Llicència per a més detalls. Els
components de tercers i l'atribució a eMule figuren a [NOTICE](../NOTICE); el projecte segueix
l'especificació [REUSE](https://reuse.software).

njMule és una reimplementació independent inspirada en [eMule](https://www.emule-project.net)
(GPL-2.0-or-later) i derivada d'aquest. No està afiliat al projecte eMule ni n'està avalat.

## Agraïments

Moltes gràcies a l'equip d'eMule i a totes les persones que han contribuït a
[eMule](https://www.emule-project.net) durant més de vint anys: el seu client manté vives les
xarxes eD2K i Kad, i el seu codi obert ha fet possible njMule.
