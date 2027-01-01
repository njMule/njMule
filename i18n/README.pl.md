<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logo njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — nowoczesny klient open source dla sieci wymiany plików eD2K i
    Kad, zgodny z eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Najnowsze wydanie" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Status kompilacji" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Bramka jakości SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Pokrycie kodu SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licencja: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Dokumentacja" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Dokumentacja</a> ·
    <a href="#pobieranie">Pobieranie</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funkcje</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Film demonstracyjny</a> ·
    <a href="https://njmule.github.io/njMule/developer">Dla programistów</a> ·
    <a href="../CHANGELOG.md">Lista zmian</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Polski</strong> — Inne języki (36)</summary>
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
        <strong>Polski</strong> ·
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
        <img alt="Transfery w aplikacji desktopowej njMule: pobierane pliki z postępem, prędkością, źródłami, stanem i pozostałym rozmiarem, filtrowane etykietami, z pierwszym plikiem rozwiniętym na źródła — każde z kolorową kropką oznaczającą aktywność oraz, gdy znane, flagą i kodem kraju" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Przegląd

njMule obsługuje eD2K i Kad 2, dzięki czemu współpracuje z istniejącą siecią eMule: jej serwerami,
węzłami Kad i klientami. Wszystkim zarządza jeden silnik:

- 🖥️ **Aplikacja desktopowa** dla systemów Windows, macOS i Linux, w 36 językach, z motywem jasnym,
  ciemnym oraz o wysokim kontraście;
- 🌍 **ten sam interfejs w przeglądarce**, chroniony hasłem, z kontem gościa tylko do odczytu;
- ⚙️ **silnik bez interfejsu (headless)** z wierszem poleceń, zdalnym API w formacie JSON i
  strumieniem zdarzeń — dla serwerów, NAS, Dockera i skryptów;
- 📥 **import profilu eMule**, zawsze wyłącznie w trybie do odczytu: serwery, kontakty, znane i
  udostępniane pliki, ustawienia, a na życzenie także tożsamość z kredytami oraz niedokończone
  pobierania.

Program dystrybuowany jest jako natywne pliki wykonywalne w języku Rust: **bez potrzeby instalacji
środowiska uruchomieniowego**. Obsługa sieci obejmuje maskowanie protokołu, IPv6, połączenia między
klientami za zaporą przez uTP lub QUIC, UPnP, NAT-PMP i PCP, serwery proxy SOCKS i HTTP, powiązanie
z interfejsem VPN oraz filtry IP. Pełna lista znajduje się w
[przeglądzie funkcji](https://njmule.github.io/njMule/docs/features).

## Pobieranie

Wszystkie pakiety znajdują się w **[najnowszym wydaniu](https://github.com/njMule/njMule/releases/latest)**
(z kopią lustrzaną na [SourceForge](https://sourceforge.net/projects/njmule/)), wraz z sumami
kontrolnymi, podpisem minisign i wykazem komponentów (SBOM); obraz Docker dostępny jest w
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| System | Pakiety | Poradnik |
|---|---|---|
| 🪟 Windows (x64; arm64 przez emulację) | instalator `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), archiwum `.zip` | [Instalacja w Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | obraz dysku `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalacja w macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statyczny headless `.tar.xz` | [Instalacja w Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalacja w Dockerze](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | pakiet `.spk` | [Instalacja na Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Następnie przejdź przez [pierwsze uruchomienie](https://njmule.github.io/njMule/docs/getting-started/first-run)
i w razie potrzeby [zweryfikuj pobrany plik](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Pliki wykonywalne nie są jeszcze podpisane certyfikatem kodu: Windows SmartScreen i macOS Gatekeeper
zapytają o potwierdzenie jeden raz.

### Szybki start z Dockerem

Zapisz hasło do interfejsu WWW w pliku, a następnie uruchom kontener:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Interfejs WWW odpowiada na porcie 4711 hosta: zaloguj się tym hasłem, aby otworzyć kreator
pierwszego uruchomienia. [Poradnik Dockera](https://njmule.github.io/njMule/docs/getting-started/install-docker)
opisuje dodanie katalogu na ukończone pobierania, Docker Compose oraz tagi obrazu.

## Dokumentacja

**[Dokumentacja njMule](https://njmule.github.io/njMule/)** (w języku angielskim) obejmuje wszystko:

- **[Podręcznik użytkownika](https://njmule.github.io/njMule/docs/intro)**: instalacja, import z
  eMule, każdy ekran i opcja aplikacji desktopowej, interfejs WWW i odwrotne proxy, tryb headless,
  usługi i wiersz poleceń, sieć, twoje dane, aktualizacje, rozwiązywanie problemów i FAQ.
- **[Podręcznik programisty](https://njmule.github.io/njMule/developer)**: budowanie ze źródeł,
  testy, natywne binaria, tworzenie pakietów, tłumaczenia, wydania oraz dokumentacja
  [API zdalnego sterowania](https://njmule.github.io/njMule/developer/api).

Źródła dokumentacji znajdują się w [`website/`](../website); jej treść udostępniona jest na
licencji CC BY-SA 4.0.

## Budowanie ze źródeł

Przy użyciu [rustup](https://rustup.rs/) (który przy pierwszym uruchomieniu instaluje przypięty
zestaw narzędzi Rust) oraz Node.js 24 (dla interfejsu Vue i Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testy silnika Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # wiersz poleceń
cargo xtask ui                                                      # budowanie i testy interfejsu
cargo xtask desktop-shell                                           # okno aplikacji desktopowej
```

[Building njMule](https://njmule.github.io/njMule/developer/building) opisuje wymagania, kompilacje
produkcyjne i tworzenie pakietów.

## Współtworzenie

Wkład w projekt jest mile widziany: zapoznaj się z [CONTRIBUTING.md](../CONTRIBUTING.md)
(Conventional Commits, podpisane commity `Signed-off-by`, styl kodu, pull requesty scalane przez
squash do chronionej gałęzi `main`) oraz [Kodeksem postępowania](../CODE_OF_CONDUCT.md). Aby zgłosić
podatność, zobacz [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Wesprzyj projekt

Jeśli njMule jest dla Ciebie przydatny, możesz wesprzeć jego rozwój:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licencja

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule jest wolnym oprogramowaniem: możesz je rozpowszechniać i/lub modyfikować zgodnie z warunkami
[GNU General Public License](../LICENSE) opublikowanej przez Free Software Foundation, w wersji 3
lub (według Twojego wyboru) dowolnej późniejszej wersji. Program rozpowszechniany jest w nadziei,
że będzie użyteczny, lecz **BEZ JAKIEJKOLWIEK GWARANCJI**; szczegóły znajdują się w licencji.
Komponenty stron trzecich oraz uznanie autorstwa eMule wymieniono w pliku [NOTICE](../NOTICE);
projekt spełnia specyfikację [REUSE](https://reuse.software).

njMule jest niezależną ponowną implementacją zainspirowaną i wywodzącą się z
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Nie jest powiązany z projektem eMule ani
przez niego zatwierdzony.

## Podziękowania

Wielkie podziękowania dla zespołu eMule oraz wszystkich osób, które przez ponad dwadzieścia lat
współtworzyły [eMule](https://www.emule-project.net): ich klient utrzymuje sieci eD2K i Kad przy
życiu, a jego otwarty kod źródłowy umożliwił powstanie njMule.
