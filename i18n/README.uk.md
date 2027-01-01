<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Логотип njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — сучасний клієнт із відкритим вихідним кодом для мереж обміну
    файлами eD2K і Kad, сумісний із eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Останній реліз" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Стан збірки" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Ворота якості SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Покриття тестами SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Ліцензія: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Документація" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Документація</a> ·
    <a href="#завантаження">Завантаження</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Можливості</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Демо-відео</a> ·
    <a href="https://njmule.github.io/njMule/developer">Розробникам</a> ·
    <a href="../CHANGELOG.md">Журнал змін</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Українська</strong> — Інші мови (36)</summary>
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
        <a href="README.bg.md">Български</a> ·
        <a href="README.ru.md">Русский</a> ·
        <strong>Українська</strong> ·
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
        <img alt="Передачі в настільному застосунку njMule: завантаження з прогресом, швидкістю, джерелами, станом і залишком, відфільтровані за мітками; перше розгорнуто до його джерел, кожне з кольоровою крапкою активності та, якщо відомо, прапором і кодом країни" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Огляд

njMule підтримує eD2K і Kad 2, тож працює з наявною мережею eMule: її серверами, вузлами Kad та
клієнтами. Усім керує один рушій:

- 🖥️ **Настільний застосунок** для Windows, macOS і Linux, 36 мовами, зі світлою, темною та
  висококонтрастною темами;
- 🌍 **той самий інтерфейс у вебі**, захищений паролем, із гостьовим доступом лише для читання;
- ⚙️ **рушій без графічного інтерфейсу (headless)** з командним рядком, JSON API віддаленого
  керування та потоком подій — для серверів, NAS, Docker і скриптів;
- 📥 **імпорт профілю eMule**, завжди лише в режимі читання: сервери, контакти, відомі та спільні
  файли, налаштування, а за запитом — ідентичність із кредитами та незавершені завантаження.

Постачається як нативні виконувані файли на Rust: **не потрібно встановлювати жодного середовища
виконання**. Мережева частина включає обфускацію протоколу, IPv6, з'єднання між клієнтами за
брандмауером через uTP або QUIC, UPnP, NAT-PMP і PCP, проксі SOCKS та HTTP, прив'язку до
інтерфейсу VPN і фільтри IP. Повний список дивіться в
[огляді можливостей](https://njmule.github.io/njMule/docs/features).

## Завантаження

Усі пакунки доступні в **[останньому релізі](https://github.com/njMule/njMule/releases/latest)**
(із дзеркалом на [SourceForge](https://sourceforge.net/projects/njmule/)), разом із контрольними
сумами, підписом minisign та переліком компонентів (SBOM); образ Docker розміщено в
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Система | Пакунки | Посібник |
|---|---|---|
| 🪟 Windows (x64; arm64 через емуляцію) | інсталятор `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), архів `.zip` | [Встановлення на Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | образ диска `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Встановлення на macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, статичний headless `.tar.xz` | [Встановлення на Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Встановлення з Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | пакунок `.spk` | [Встановлення на Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Далі перейдіть до [першого запуску](https://njmule.github.io/njMule/docs/getting-started/first-run)
та за бажанням [перевірте завантаження](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Виконувані файли ще не підписані сертифікатом коду: Windows SmartScreen та macOS Gatekeeper один
раз запитають підтвердження.

### Швидкий старт із Docker

Запишіть пароль для вебінтерфейсу у файл і запустіть контейнер:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Вебінтерфейс відповідає на порту 4711 хоста: увійдіть із цим паролем, і відкриється майстер
першого запуску. [Посібник із Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
описує підключення теки для завершених завантажень, Docker Compose і теги образу.

## Документація

**[Документація njMule](https://njmule.github.io/njMule/)** (англійською мовою) охоплює все:

- **[Посібник користувача](https://njmule.github.io/njMule/docs/intro)**: встановлення, імпорт із
  eMule, кожен екран і параметр настільного застосунку, вебінтерфейс та зворотні проксі, робота
  headless, служби й командний рядок, мережа, ваші дані, оновлення, вирішення проблем і поширені
  запитання.
- **[Посібник розробника](https://njmule.github.io/njMule/developer)**: збирання з вихідного
  коду, тести, нативні двійкові файли, пакування, переклади, релізи та довідник
  [API віддаленого керування](https://njmule.github.io/njMule/developer/api).

Вихідні файли документації містяться в [`website/`](../website); її текст поширюється за ліцензією
CC BY-SA 4.0.

## Збирання з вихідного коду

За допомогою [rustup](https://rustup.rs/) (який під час першого використання встановить закріплений
інструментарій Rust) і Node.js 24 (для інтерфейсу Vue та Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # тести рушія на Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # командний рядок
cargo xtask ui                                                      # збирання й тести інтерфейсу
cargo xtask desktop-shell                                           # настільне вікно
```

[Building njMule](https://njmule.github.io/njMule/developer/building) пояснює передумови, релізні
збірки та пакування.

## Участь у розробці

Внески вітаються: прочитайте [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
підписані коміти, стиль коду, pull request'и зі squash-злиттям до захищеної гілки `main`) та
[Кодекс поведінки](../CODE_OF_CONDUCT.md). Щоб повідомити про вразливість, дивіться
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Підтримайте проєкт

Якщо njMule корисний для вас, ви можете підтримати його розробку:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Ліцензія

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule — вільне програмне забезпечення: ви можете поширювати та/або змінювати його на умовах
[GNU General Public License](../LICENSE), опублікованої Free Software Foundation, версії 3 або (на
ваш вибір) будь-якої пізнішої версії. Програма поширюється в надії, що вона буде корисною, але
**БЕЗ ЖОДНОЇ ГАРАНТІЇ**; подробиці дивіться в ліцензії. Сторонні компоненти та згадка про eMule
перелічені в [NOTICE](../NOTICE); проєкт відповідає специфікації [REUSE](https://reuse.software).

njMule — це незалежна повторна реалізація, натхненна та похідна від
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Проєкт не пов'язаний із проєктом eMule
та не схвалений ним.

## Подяки

Щира подяка команді eMule та всім, хто понад двадцять років робить внесок у
[eMule](https://www.emule-project.net): їхній клієнт підтримує життя мереж eD2K і Kad, а його
відкритий вихідний код зробив можливим njMule.
