<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Лого на njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — модерен клиент с отворен код за мрежите за споделяне на
    файлове eD2K и Kad, съвместим с eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Последна версия" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Статус на компилацията" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Праг за качество SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Покритие на тестовете SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Лиценз: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Документация" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Документация</a> ·
    <a href="#изтегляне">Изтегляне</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Възможности</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Демо видео</a> ·
    <a href="https://njmule.github.io/njMule/developer">За разработчици</a> ·
    <a href="../CHANGELOG.md">Списък с промените</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Български</strong> — Други езици (36)</summary>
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
        <a href="README.fi.md">Suomi</a> ·
        <a href="README.sv.md">Svenska</a> ·
        <a href="README.vi.md">Tiếng Việt</a> ·
        <a href="README.tr.md">Türkçe</a> ·
        <a href="README.el.md">Ελληνικά</a> ·
        <strong>Български</strong> ·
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
        <img alt="Преносите в настолното приложение njMule: изтегляния с напредък, скорост, източници, състояние и оставащ обем, филтрирани с етикети, като първото е разгънато към източниците си, всеки с цветна точка за активността и, когато е известно, знамето и кода на държавата" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Общ преглед

njMule поддържа eD2K и Kad 2, така че работи със съществуващата мрежа eMule: нейните сървъри,
Kad възли и клиенти. Един двигател управлява всичко:

- 🖥️ **Настолно приложение** за Windows, macOS и Linux, на 36 езика, със светла, тъмна и
  висококонтрастна тема;
- 🌍 **същият интерфейс в уеб**, защитен с парола, с достъп за гости само за четене;
- ⚙️ **двигател без графичен интерфейс (headless)** с команден ред, JSON API за отдалечено
  управление и поток от събития — за сървъри, NAS, Docker и скриптове;
- 📥 **импортиране на профил от eMule**, винаги само за четене: сървъри, контакти, познати и
  споделени файлове, настройки и, по желание, самоличността с кредитите и недовършените изтегляния.

Разпространява се като нативни изпълними файлове на Rust: **без нужда от инсталиране на среда за
изпълнение**. Мрежовите възможности включват обфускация на протокола, IPv6, връзки между клиенти
зад защитна стена през uTP или QUIC, UPnP, NAT-PMP и PCP, SOCKS и HTTP проксита, обвързване с VPN
интерфейс и IP филтри. Пълният списък е в
[обиколката на възможностите](https://njmule.github.io/njMule/docs/features).

## Изтегляне

Всички пакети са в **[последната версия](https://github.com/njMule/njMule/releases/latest)** (с
огледало в [SourceForge](https://sourceforge.net/projects/njmule/)), заедно с контролни суми,
подпис minisign и списък на компонентите (SBOM); образът за Docker е в
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Система | Пакети | Ръководство |
|---|---|---|
| 🪟 Windows (x64; arm64 чрез емулация) | инсталатор `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), архив `.zip` | [Инсталиране в Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | дисков образ `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Инсталиране в macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, статичен headless `.tar.xz` | [Инсталиране в Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Инсталиране с Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | пакет `.spk` | [Инсталиране в Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

След това следвайте [първото стартиране](https://njmule.github.io/njMule/docs/getting-started/first-run)
и, ако желаете, [проверете изтегления файл](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Изпълнимите файлове все още не са подписани със сертификат за код: Windows SmartScreen и macOS
Gatekeeper ще поискат потвърждение веднъж.

### Бърз старт с Docker

Запишете парола за уеб интерфейса във файл и стартирайте контейнера:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Уеб интерфейсът отговаря на порт 4711 на хоста: влезте с тази парола и ще се отвори съветникът за
първо стартиране. [Ръководството за Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
добавя папка за завършените изтегляния, Docker Compose и таговете на образа.

## Документация

**[Документацията на njMule](https://njmule.github.io/njMule/)** (на английски) обхваща всичко:

- **[Ръководство за потребителя](https://njmule.github.io/njMule/docs/intro)**: инсталиране,
  импортиране от eMule, всеки екран и настройка на настолното приложение, уеб интерфейс и обратни
  проксита, headless употреба, услуги и команден ред, мрежа, вашите данни, актуализации,
  отстраняване на проблеми и ЧЗВ.
- **[Ръководство за разработчици](https://njmule.github.io/njMule/developer)**: компилиране от
  изходен код, тестове, нативни двоични файлове, пакетиране, преводи, издания и справочник на
  [API за отдалечено управление](https://njmule.github.io/njMule/developer/api).

Изходните файлове на документацията са в [`website/`](../website); текстът ѝ е под лиценз
CC BY-SA 4.0.

## Компилиране от изходен код

С [rustup](https://rustup.rs/) (който инсталира фиксирания инструментариум на Rust при първа
употреба) и Node.js 24 (за интерфейса Vue и Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # тестове на Rust двигателя
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # командният ред
cargo xtask ui                                                      # компилиране и тестове на интерфейса
cargo xtask desktop-shell                                           # настолният прозорец
```

[Building njMule](https://njmule.github.io/njMule/developer/building) описва предпоставките,
компилациите за издаване и пакетирането.

## Принос

Приносите са добре дошли: прочетете [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
подписани commit-и, стил на кода, squash-merge pull заявки към защитения клон `main`) и
[Кодекса за поведение](../CODE_OF_CONDUCT.md). За докладване на уязвимост вижте
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Подкрепете проекта

Ако njMule ви е полезен, можете да подкрепите развитието му:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Лиценз

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule е свободен софтуер: можете да го разпространявате и/или променяте съгласно условията на
[GNU General Public License](../LICENSE), публикуван от Free Software Foundation — версия 3 на
лиценза или (по ваш избор) всяка по-нова версия. Разпространява се с надеждата, че ще бъде полезен,
но **БЕЗ НИКАКВА ГАРАНЦИЯ**; вижте лиценза за подробности. Компонентите на трети страни и
признанието за eMule са посочени в [NOTICE](../NOTICE); проектът следва спецификацията
[REUSE](https://reuse.software).

njMule е независима нова реализация, вдъхновена и производна на
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Не е свързан с проекта eMule и не е
одобрен от него.

## Благодарности

Големи благодарности на екипа на eMule и на всички, които повече от двадесет години допринасят за
[eMule](https://www.emule-project.net): техният клиент поддържа мрежите eD2K и Kad живи, а
отвореният му код направи njMule възможен.
