<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logo njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — moderní open-source klient pro sítě sdílení souborů eD2K a Kad,
    kompatibilní s eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Nejnovější vydání" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Stav sestavení" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Brána kvality SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Pokrytí kódu SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licence: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentace" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentace</a> ·
    <a href="#ke-stažení">Ke stažení</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funkce</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Ukázkové video</a> ·
    <a href="https://njmule.github.io/njMule/developer">Vývojáři</a> ·
    <a href="../CHANGELOG.md">Seznam změn</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Čeština</strong> — Další jazyky (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <strong>Čeština</strong> ·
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
        <img alt="Přenosy v desktopové aplikaci njMule: stahování s průběhem, rychlostí, zdroji, stavem a zbývajícím časem, filtrované štítky, s prvním stahováním rozbaleným na jeho zdroje, kde barevný bod ukazuje činnost zdroje a při dostupnosti také vlajku a kód země" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Přehled

njMule podporuje eD2K a Kad 2, takže spolupracuje se stávající sítí eMule: jejími servery, uzly Kad
i klienty. Vše pohání jedno jádro:

- 🖥️ **Desktopová aplikace** pro Windows, macOS a Linux v 36 jazycích se světlým, tmavým a vysoce
  kontrastním motivem;
- 🌍 **stejné rozhraní na webu**, chráněné heslem, s účtem hosta jen pro čtení;
- ⚙️ **bezhlavý engine (headless)** s příkazovým řádkem, JSON API pro vzdálené ovládání a proudem
  událostí pro servery, NAS, Docker a skripty;
- 📥 **import profilu eMule**, vždy jen pro čtení: servery, kontakty, známé a sdílené soubory,
  nastavení a na přání také identita s kredity a nedokončená stahování.

Distribuuje se jako nativní spustitelné soubory v Rustu: **není třeba instalovat žádný runtime**.
Síťová vrstva zahrnuje obfuskaci protokolu, IPv6, spojení mezi klienty za firewallem přes uTP nebo
QUIC, UPnP, NAT-PMP a PCP, SOCKS a HTTP proxy, vazbu na rozhraní VPN a IP filtry. Úplný seznam
najdete v [přehledu funkcí](https://njmule.github.io/njMule/docs/features).

## Ke stažení

Všechny balíčky najdete v **[nejnovějším vydání](https://github.com/njMule/njMule/releases/latest)**
(se zrcadlem na [SourceForge](https://sourceforge.net/projects/njmule/)), včetně kontrolních součtů,
podpisu minisign a seznamu komponent SBOM; obraz Docker je v
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Systém | Balíčky | Návod |
|---|---|---|
| 🪟 Windows (x64; arm64 přes emulaci) | instalátor `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), archiv `.zip` | [Instalace na Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | obraz disku `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalace na macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statický headless `.tar.xz` | [Instalace na Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalace s Dockerem](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | balíček `.spk` | [Instalace na Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Poté postupujte podle [prvního spuštění](https://njmule.github.io/njMule/docs/getting-started/first-run)
a případně [ověřte stažený soubor](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Spustitelné soubory zatím nejsou podepsány certifikátem kódu: Windows SmartScreen a macOS Gatekeeper
se jednou zeptají na potvrzení.

### Rychlý start s Dockerem

Zapište heslo pro webové rozhraní do souboru a spusťte kontejner:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Webové rozhraní naslouchá na portu 4711 hostitele: přihlaste se tímto heslem a otevře se průvodce
prvním spuštěním. [Průvodce Dockerem](https://njmule.github.io/njMule/docs/getting-started/install-docker)
doplňuje složku pro dokončená stahování, Docker Compose a značky obrazu.

## Dokumentace

**[Dokumentace njMule](https://njmule.github.io/njMule/)** (v angličtině) pokrývá vše:

- **[Uživatelská příručka](https://njmule.github.io/njMule/docs/intro)**: instalace, import z eMule,
  každá obrazovka a volba desktopové aplikace, webové rozhraní a reverzní proxy, provoz bez GUI,
  služby a příkazový řádek, sítě, vaše data, aktualizace, řešení problémů a FAQ.
- **[Vývojářská příručka](https://njmule.github.io/njMule/developer)**: sestavení ze zdrojových
  kódů, testy, nativní binárky, balíčkování, překlady, vydání a referenční příručka
  [API pro vzdálené ovládání](https://njmule.github.io/njMule/developer/api).

Zdrojové soubory dokumentace jsou v adresáři [`website/`](../website); její text podléhá licenci
CC BY-SA 4.0.

## Sestavení ze zdrojových kódů

S nástrojem [rustup](https://rustup.rs/) (který při prvním použití nainstaluje připnutý toolchain
Rustu) a Node.js 24 (pro rozhraní Vue a Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testy enginu v Rustu
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # příkazový řádek
cargo xtask ui                                                      # sestavení a testy rozhraní
cargo xtask desktop-shell                                           # desktopové okno
```

[Sestavení njMule](https://njmule.github.io/njMule/developer/building) popisuje předpoklady,
produkční sestavení a balíčkování.

## Přispívání

Příspěvky jsou vítány: přečtěte si [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
podepsané commity `Signed-off-by`, styl kódu, squash-merge pull requesty do chráněné větve `main`) a
[Kodex chování](../CODE_OF_CONDUCT.md). Postup pro nahlášení zranitelnosti najdete v
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Podpořte projekt

Pokud je pro vás njMule užitečný, můžete podpořit jeho vývoj:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licence

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule je svobodný software: můžete jej dále šířit a/nebo upravovat za podmínek
[GNU General Public License](../LICENSE) vydané Free Software Foundation, a to buď verze 3, nebo
(podle vašeho výběru) kterékoli pozdější verze. Je šířen v naději, že bude užitečný, avšak
**BEZ JAKÉKOLI ZÁRUKY**; podrobnosti naleznete v licenci. Komponenty třetích stran a uvedení
autorství eMule jsou vypsány v [NOTICE](../NOTICE); projekt dodržuje specifikaci
[REUSE](https://reuse.software).

njMule je nezávislá reimplementace inspirovaná a odvozená od [eMule](https://www.emule-project.net)
(GPL-2.0-or-later). Není propojen s projektem eMule ani jím není schválen.

## Poděkování

Velké díky týmu eMule a všem, kdo do [eMule](https://www.emule-project.net) přispívali více než
dvacet let: jejich klient udržuje sítě eD2K a Kad při životě a jeho otevřený zdrojový kód umožnil
vznik njMule.
