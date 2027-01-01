<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logo di njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — un client moderno e open source per le reti di condivisione
    file eD2K e Kad, compatibile con eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Ultima versione" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Stato della build" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Quality gate SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Copertura del codice SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licenza: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentazione" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentazione</a> ·
    <a href="#download">Download</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funzionalità</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Video dimostrativo</a> ·
    <a href="https://njmule.github.io/njMule/developer">Sviluppatori</a> ·
    <a href="../CHANGELOG.md">Changelog</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Italiano</strong> — Altre lingue (36)</summary>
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
        <strong>Italiano</strong> ·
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
        <img alt="I trasferimenti dell'app desktop njMule: i download con avanzamento, velocità, fonti, stato e rimanente, filtrati per etichette, con il primo aperto sulle proprie fonti, ciascuna con un pallino colorato che ne indica l'attività e, quando noto, la bandiera e il codice del paese" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Panoramica

njMule supporta eD2K e Kad 2, quindi funziona con la rete eMule esistente: i suoi server, i suoi
nodi Kad e i suoi client. Un unico motore fa girare tutto:

- 🖥️ **Un'app desktop** per Windows, macOS e Linux, in 36 lingue, con temi chiaro, scuro e ad alto
  contrasto;
- 🌍 **la stessa interfaccia sul web**, protetta da password, con un utente ospite in sola lettura;
- ⚙️ **un motore headless** con riga di comando, API JSON di controllo remoto e flusso di eventi,
  per server, NAS, Docker e script;
- 📥 **l'importazione di un profilo eMule**, sempre in sola lettura: server, contatti, file noti e
  condivisi, preferenze e, su richiesta, l'identità con i relativi crediti e i download in corso.

Viene distribuito come eseguibili nativi in Rust: **nessun runtime da installare**. La rete include
offuscamento del protocollo, IPv6, connessioni tra client dietro firewall tramite uTP o QUIC, UPnP,
NAT-PMP e PCP, proxy SOCKS e HTTP, associazione a un'interfaccia VPN e filtri IP. Il
[tour delle funzionalità](https://njmule.github.io/njMule/docs/features) riporta l'elenco completo.

## Download

Ogni pacchetto è nell'**[ultima release](https://github.com/njMule/njMule/releases/latest)** (con
mirror su [SourceForge](https://sourceforge.net/projects/njmule/)), completo di checksum, firma
minisign e SBOM; l'immagine Docker è su
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistema | Pacchetti | Guida |
|---|---|---|
| 🪟 Windows (x64; arm64 tramite emulazione) | installer `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), archivio `.zip` | [Installare su Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | immagine disco `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Installare su macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` statico headless | [Installare su Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Installare con Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | pacchetto `.spk` | [Installare su Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Segui poi il [primo avvio](https://njmule.github.io/njMule/docs/getting-started/first-run) e, se
desideri, [verifica il download](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Gli eseguibili non sono ancora firmati con certificato di codice: Windows SmartScreen e macOS
Gatekeeper chiederanno conferma una sola volta.

### Avvio rapido con Docker

Scrivi una password per l'interfaccia web in un file, poi avvia il container:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

L'interfaccia web risponde sulla porta 4711 dell'host: accedi con quella password e si aprirà la
procedura di primo avvio. La
[guida Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) aggiunge una
cartella per i download completati, Docker Compose e i tag dell'immagine.

## Documentazione

La **[documentazione di njMule](https://njmule.github.io/njMule/)** (in inglese) copre tutto:

- **[Guida utente](https://njmule.github.io/njMule/docs/intro)**: installazione, importazione da
  eMule, ogni schermata e opzione dell'app desktop, interfaccia web e reverse proxy, uso headless,
  servizi e riga di comando, rete, i tuoi dati, aggiornamenti, risoluzione dei problemi e FAQ.
- **[Guida per sviluppatori](https://njmule.github.io/njMule/developer)**: compilazione dai
  sorgenti, test, binari nativi, pacchettizzazione, traduzioni, release e riferimento dell'[API di
  controllo remoto](https://njmule.github.io/njMule/developer/api).

I sorgenti della documentazione si trovano in [`website/`](../website); il testo è sotto licenza
CC BY-SA 4.0.

## Compilazione dai sorgenti

Con [rustup](https://rustup.rs/) (che installa automaticamente la toolchain Rust fissata al primo
utilizzo) e Node.js 24 (per l'interfaccia Vue e la CLI di Tauri):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testa il motore Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # la riga di comando
cargo xtask ui                                                      # compila e testa l'interfaccia
cargo xtask desktop-shell                                           # la finestra desktop
```

[Compilare njMule](https://njmule.github.io/njMule/developer/building) illustra i prerequisiti, le
build di release e la creazione dei pacchetti.

## Contribuire

I contributi sono benvenuti: leggi [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
commit firmati `Signed-off-by`, stile di codice, pull request unite con squash su un branch `main`
protetto) e il [Codice di condotta](../CODE_OF_CONDUCT.md). Per segnalare una vulnerabilità,
consulta [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Sostieni il progetto

Se njMule ti è utile, puoi sostenere il suo sviluppo:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licenza

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule è software libero: puoi ridistribuirlo e/o modificarlo secondo i termini della
[GNU General Public License](../LICENSE) pubblicata dalla Free Software Foundation, nella versione
3 o (a tua scelta) in qualsiasi versione successiva. È distribuito nella speranza che sia utile, ma
**SENZA ALCUNA GARANZIA**; consulta la Licenza per i dettagli. I componenti di terze parti e
l'attribuzione a eMule sono elencati in [NOTICE](../NOTICE); il progetto segue la specifica
[REUSE](https://reuse.software).

njMule è una reimplementazione indipendente ispirata e derivata da
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Non è affiliato né approvato dal
progetto eMule.

## Ringraziamenti

Un grande grazie al team di eMule e a tutti coloro che hanno contribuito a
[eMule](https://www.emule-project.net) in oltre vent'anni: il loro client mantiene vive le reti
eD2K e Kad, e il suo codice open source ha reso possibile njMule.
