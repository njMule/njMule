<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule-Logo" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — ein moderner Open-Source-Client für die
    Filesharing-Netzwerke eD2K und Kad, kompatibel mit eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Neueste Version" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Build-Status" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud Quality Gate" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud Testabdeckung" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Lizenz: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentation" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentation</a> ·
    <a href="#download">Download</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funktionen</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Demo-Video</a> ·
    <a href="https://njmule.github.io/njMule/developer">Entwickler</a> ·
    <a href="../CHANGELOG.md">Changelog</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Deutsch</strong> — Weitere Sprachen (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <a href="README.da.md">Dansk</a> ·
        <strong>Deutsch</strong> ·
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
        <img alt="Die Transfers der Desktop-App njMule: Downloads mit Fortschritt, Geschwindigkeit, Quellen, Status und verbleibender Zeit, nach Chips gefiltert, wobei der erste Download seine Quellen anzeigt, jeweils mit einem farbigen Punkt für den Status sowie Flagge und Ländercode, sofern bekannt" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Überblick

njMule unterstützt eD2K und Kad 2 und arbeitet daher mit dem bestehenden eMule-Netzwerk zusammen:
seinen Servern, Kad-Knoten und Clients. Eine einzige Engine übernimmt alles:

- 🖥️ **Eine Desktop-App** für Windows, macOS und Linux in 36 Sprachen mit hellem, dunklem und
  kontrastreichem Design;
- 🌍 **dieselbe Oberfläche im Web**, passwortgeschützt, mit schreibgeschütztem Gastzugang;
- ⚙️ **eine Headless-Engine** mit Befehlszeile, JSON-Fernsteuerungs-API und Ereignisstrom für
  Server, NAS, Docker und Skripte;
- 📥 **Import eines eMule-Profils**, stets ausschließlich lesend: Server, Kontakte, bekannte und
  freigegebene Dateien, Einstellungen sowie auf Wunsch die Identität samt Credits und
  unvollständigen Downloads.

Ausgeliefert werden native Rust-Programme: **keine Laufzeitumgebung erforderlich**. Zu den
Netzwerkfunktionen zählen Protokollverschleierung, IPv6, Verbindungen zwischen Clients hinter
Firewalls über uTP oder QUIC, UPnP, NAT-PMP und PCP, SOCKS- und HTTP-Proxys, Bindung an eine
VPN-Schnittstelle sowie IP-Filter. Die vollständige Liste bietet der
[Funktionsüberblick](https://njmule.github.io/njMule/docs/features).

## Download

Alle Pakete stehen im **[neuesten Release](https://github.com/njMule/njMule/releases/latest)**
bereit (gespiegelt auf [SourceForge](https://sourceforge.net/projects/njmule/)), samt Prüfsummen,
minisign-Signatur und Software Bill of Materials (SBOM); das Docker-Image liegt in der
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| System | Pakete | Anleitung |
|---|---|---|
| 🪟 Windows (x64; arm64 per Emulation) | `.msi`-Installer, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip`-Archiv | [Unter Windows installieren](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple Silicon) | `.dmg`-Image, [Homebrew](https://github.com/njMule/homebrew-tap) | [Unter macOS installieren](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statisches Headless-`.tar.xz` | [Unter Linux installieren](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Mit Docker installieren](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk`-Paket | [Auf Synology installieren](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Folgen Sie anschließend dem [ersten Start](https://njmule.github.io/njMule/docs/getting-started/first-run)
und [überprüfen Sie Ihren Download](https://njmule.github.io/njMule/docs/getting-started/verify-downloads),
falls gewünscht. Die ausführbaren Dateien sind noch nicht code-signiert: Windows SmartScreen und
macOS Gatekeeper fragen einmalig nach.

### Schnellstart mit Docker

Schreiben Sie ein Passwort für die Weboberfläche in eine Datei und starten Sie den Container:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Die Weboberfläche antwortet auf Port 4711 des Hosts: Melden Sie sich mit diesem Passwort an, dann
öffnet sich der Einrichtungsassistent. Die
[Docker-Anleitung](https://njmule.github.io/njMule/docs/getting-started/install-docker) ergänzt
einen Ordner für fertige Downloads, Docker Compose und die Image-Tags.

## Dokumentation

Die **[njMule-Dokumentation](https://njmule.github.io/njMule/)** (auf Englisch) deckt alles ab:

- **[Benutzerhandbuch](https://njmule.github.io/njMule/docs/intro)**: Installation, Import aus
  eMule, jede Ansicht und Option der Desktop-App, Weboberfläche und Reverse-Proxys, Headless-Betrieb,
  Dienste und Befehlszeile, Netzwerk, Ihre Daten, Updates, Fehlerbehebung und FAQ.
- **[Entwicklerhandbuch](https://njmule.github.io/njMule/developer)**: Bauen aus dem Quellcode,
  Tests, native Binärdateien, Paketierung, Übersetzungen, Releases und die Referenz der
  [Fernsteuerungs-API](https://njmule.github.io/njMule/developer/api).

Die Quellen der Dokumentation liegen in [`website/`](../website); ihr Text steht unter CC BY-SA 4.0.

## Aus dem Quellcode bauen

Mit [rustup](https://rustup.rs/) (installiert die festgelegte Rust-Toolchain beim ersten Aufruf)
und Node.js 24 (für die Vue-Oberfläche und Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # Rust-Engine testen
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # Befehlszeile
cargo xtask ui                                                      # Oberfläche bauen und testen
cargo xtask desktop-shell                                           # Desktop-Fenster
```

[Building njMule](https://njmule.github.io/njMule/developer/building) erläutert Voraussetzungen,
Release-Builds und Paketierung.

## Mitwirken

Beiträge sind willkommen: Lesen Sie [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
signierte Commits, Codestil, Squash-Merge-Pull-Requests auf den geschützten Branch `main`) sowie
den [Verhaltenskodex](../CODE_OF_CONDUCT.md). Hinweise zum Melden von Sicherheitslücken finden Sie
in [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Projekt unterstützen

Wenn Ihnen njMule nützlich ist, können Sie die Weiterentwicklung unterstützen:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Lizenz

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule ist freie Software: Sie können sie unter den Bedingungen der von der Free Software
Foundation veröffentlichten [GNU General Public License](../LICENSE), entweder Version 3 der Lizenz
oder (nach Ihrer Wahl) jeder neueren Version, weitergeben und/oder modifizieren. Die Veröffentlichung
erfolgt in der Hoffnung, dass sie Ihnen von Nutzen sein wird, aber **OHNE IRGENDEINE GARANTIE**;
Einzelheiten finden Sie in der Lizenz. Drittanbieterkomponenten und die Nennung von eMule sind in
[NOTICE](../NOTICE) aufgeführt; das Projekt folgt der [REUSE](https://reuse.software)-Spezifikation.

njMule ist eine eigenständige Neuimplementierung, inspiriert von und abgeleitet aus
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Es steht in keiner Verbindung zum
eMule-Projekt und wird nicht von diesem unterstützt.

## Danksagungen

Vielen Dank an das eMule-Team und alle, die seit über zwanzig Jahren zu
[eMule](https://www.emule-project.net) beigetragen haben: Ihr Client hält die Netze eD2K und Kad am
Leben, und sein offener Quellcode hat njMule möglich gemacht.
