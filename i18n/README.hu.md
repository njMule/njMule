<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule logó" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — modern, nyílt forráskódú kliens az eD2K és Kad
    fájlmegosztó hálózatokhoz, eMule-kompatibilis működéssel.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Legújabb kiadás" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Build állapot" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud minőségi kapu" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud lefedettség" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licenc: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentáció" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentáció</a> ·
    <a href="#letöltés">Letöltés</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funkciók</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Bemutató videó</a> ·
    <a href="https://njmule.github.io/njMule/developer">Fejlesztőknek</a> ·
    <a href="../CHANGELOG.md">Változásnapló</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Magyar</strong> — További nyelvek (36)</summary>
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
        <strong>Magyar</strong> ·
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
        <img alt="Az njMule asztali alkalmazás átvitelei: a letöltések folyamatukkal, sebességükkel, forrásaikkal, állapotukkal és hátralévő mennyiségükkel, címkékkel szűrve, az első a forrásaira kinyitva, mindegyiknél színes ponttal az állapot jelzésére, valamint ismert esetben az ország zászlajával és kódjával" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Áttekintés

Az njMule támogatja az eD2K és Kad 2 protokollokat, így együttműködik a meglévő eMule hálózattal:
annak szervereivel, Kad csomópontjaival és klienseivel. Egyetlen motor működtet mindent:

- 🖥️ **Asztali alkalmazás** Windows, macOS és Linux rendszerekre, 36 nyelven, világos, sötét és
  nagy kontrasztú témákkal;
- 🌍 **ugyanez a felület weben**, jelszóval védve, csak olvasható vendég hozzáféréssel;
- ⚙️ **grafikus felület nélküli (headless) motor** parancssorral, JSON távvezérlő API-val és
  eseményfolyammal szerverekhez, NAS-hoz, Dockerhez és szkriptekhez;
- 📥 **eMule profil importálása**, mindig csak olvasási módban: szerverek, kapcsolatok, ismert és
  megosztott fájlok, beállítások, valamint kérésre az identitás a kreditjeivel és a befejezetlen
  letöltések.

Natív Rust végrehajtható fájlokként érkezik: **nincs szükség külön futtatókörnyezetre**. A
hálózati réteg tartalmazza a protokoll-elrejtést, az IPv6-ot, a tűzfal mögötti kliensek közötti
kapcsolatot uTP vagy QUIC felett, az UPnP, NAT-PMP és PCP támogatást, SOCKS és HTTP proxykat,
VPN-felülethez kötést és IP-szűrőket. A teljes lista a
[funkciók bemutatásában](https://njmule.github.io/njMule/docs/features) található.

## Letöltés

Minden csomag megtalálható a **[legújabb kiadásnál](https://github.com/njMule/njMule/releases/latest)**
([SourceForge](https://sourceforge.net/projects/njmule/) tükörrel), ellenőrző összegekkel, minisign
aláírással és szoftver-összetevőlistával (SBOM); a Docker-kép a
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)** tárban érhető el.

| Rendszer | Csomagok | Útmutató |
|---|---|---|
| 🪟 Windows (x64; arm64 emulációval) | `.msi` telepítő, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip` archívum | [Telepítés Windowsra](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg` lemezkép, [Homebrew](https://github.com/njMule/homebrew-tap) | [Telepítés macOS-re](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statikus headless `.tar.xz` | [Telepítés Linuxra](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Telepítés Dockerrel](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk` csomag | [Telepítés Synology-ra](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Ezután kövesd az [első indítás](https://njmule.github.io/njMule/docs/getting-started/first-run)
lépéseit, és igény szerint [ellenőrizd a letöltést](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
A végrehajtható fájlok még nincsenek kódaláírva: a Windows SmartScreen és a macOS Gatekeeper
egyszer rákérdez.

### Gyors kezdés Dockerrel

Írj egy jelszót a webes felülethez egy fájlba, majd indítsd el a konténert:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

A webes felület a gazdagép 4711-es portján érhető el: jelentkezz be ezzel a jelszóval, és megnyílik
az első indítás varázsló. A [Docker-útmutató](https://njmule.github.io/njMule/docs/getting-started/install-docker)
bemutatja a befejezett letöltések mappáját, a Docker Compose használatát és a képcímkéket.

## Dokumentáció

Az **[njMule dokumentáció](https://njmule.github.io/njMule/)** (angol nyelven) mindenre kiterjed:

- **[Felhasználói útmutató](https://njmule.github.io/njMule/docs/intro)**: telepítés, importálás
  eMule-ból, az asztali alkalmazás minden képernyője és beállítása, webes felület és fordított
  proxyk, headless használat, szolgáltatások és parancssor, hálózat, adataid, frissítések,
  hibaelhárítás és GYIK.
- **[Fejlesztői útmutató](https://njmule.github.io/njMule/developer)**: fordítás forrásból,
  tesztek, natív binárisok, csomagolás, fordítások, kiadások és a
  [távvezérlő API](https://njmule.github.io/njMule/developer/api) referenciája.

A dokumentáció forrása a [`website/`](../website) mappában található; szövege CC BY-SA 4.0 licenc
alatt áll.

## Fordítás forráskódból

[rustup](https://rustup.rs/) (amely első használatkor telepíti a rögzített Rust eszközkészletet) és
Node.js 24 segítségével (a Vue felülethez és a Tauri CLI-hez):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # a Rust motor tesztelése
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # a parancssor
cargo xtask ui                                                      # a felület fordítása és tesztje
cargo xtask desktop-shell                                           # az asztali ablak
```

A [Building njMule](https://njmule.github.io/njMule/developer/building) oldal részletezi az
előfeltételeket, a kiadási fordításokat és a csomagolást.

## Közreműködés

Minden hozzájárulást szívesen látunk: olvasd el a [CONTRIBUTING.md](../CONTRIBUTING.md) fájlt
(Conventional Commits, aláírt commitok, kódstílus, squash-merge pull requestek a védett `main`
ágra) és a [Magatartási kódexet](../CODE_OF_CONDUCT.md). Sebezhetőség bejelentéséhez lásd a
[SECURITY.md](../SECURITY.md) fájlt.

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Projekt támogatása

Ha az njMule hasznos számodra, támogathatod a fejlesztését:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licenc

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

Az njMule szabad szoftver: a Free Software Foundation által kiadott
[GNU General Public License](../LICENSE) 3. verziója vagy (választásod szerint) bármely későbbi
verziója alapján terjeszthető és/vagy módosítható. Abban a reményben terjesztjük, hogy hasznos
lesz, de **MINDENFÉLE GARANCIA NÉLKÜL**; a részletekért lásd a Licencet. A harmadik féltől származó
összetevők és az eMule megnevezése a [NOTICE](../NOTICE) fájlban találhatók; a projekt követi a
[REUSE](https://reuse.software) specifikációt.

Az njMule az [eMule](https://www.emule-project.net) (GPL-2.0-or-later) által ihletett és abból
származtatott, független újraimplementáció. Nem áll kapcsolatban az eMule projekttel, és az nem
támogatja hivatalosan.

## Köszönetnyilvánítás

Köszönet az eMule csapatának és mindenkinek, aki több mint húsz éven át hozzájárult az
[eMule](https://www.emule-project.net) fejlesztéséhez: kliensük életben tartja az eD2K és Kad
hálózatokat, nyílt forráskódja pedig lehetővé tette az njMule létrejöttét.
