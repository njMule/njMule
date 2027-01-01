<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Логотип njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — современный клиент с открытым исходным кодом для сетей обмена
    файлами eD2K и Kad, совместимый с eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Последний релиз" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Статус сборки" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Ворота качества SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Покрытие тестами SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Лицензия: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Документация" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Документация</a> ·
    <a href="#скачать">Скачать</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Возможности</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Демо-видео</a> ·
    <a href="https://njmule.github.io/njMule/developer">Разработчикам</a> ·
    <a href="../CHANGELOG.md">История изменений</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Русский</strong> — Другие языки (36)</summary>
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
        <strong>Русский</strong> ·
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
        <img alt="Передачи в настольном приложении njMule: загрузки с прогрессом, скоростью, источниками, состоянием и остатком, отфильтрованные по тегам; первая раскрыта на свои источники, у каждого цветная точка состояния и, если известно, флаг и код страны" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Обзор

njMule поддерживает eD2K и Kad 2, поэтому работает с существующей сетью eMule: её серверами,
узлами Kad и клиентами. Всё работает на едином движке:

- 🖥️ **Настольное приложение** для Windows, macOS и Linux на 36 языках, со светлой, тёмной и
  высококонтрастной темами;
- 🌍 **тот же интерфейс в браузере**, защищённый паролем, с гостевым доступом только для чтения;
- ⚙️ **движок без графического интерфейса (headless)** с командной строкой, JSON API для
  удалённого управления и потоком событий — для серверов, NAS, Docker и скриптов;
- 📥 **импорт профиля eMule**, всегда только в режиме чтения: серверы, контакты, известные и
  расшаренные файлы, настройки, а по запросу — личность с кредитами и незавершённые загрузки.

Поставляется в виде нативных исполняемых файлов на Rust: **не требуется устанавливать никакую
среду выполнения**. Сетевая часть включает обфускацию протокола, IPv6, соединения между клиентами
за файрволом через uTP или QUIC, UPnP, NAT-PMP и PCP, прокси SOCKS и HTTP, привязку к интерфейсу
VPN и фильтры IP. Полный список приведён в
[обзоре возможностей](https://njmule.github.io/njMule/docs/features).

## Скачать

Все пакеты доступны на странице **[последнего релиза](https://github.com/njMule/njMule/releases/latest)**
(с зеркалом на [SourceForge](https://sourceforge.net/projects/njmule/)), вместе с контрольными
суммами, подписью minisign и перечнем компонентов (SBOM); образ Docker опубликован в
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Система | Пакеты | Руководство |
|---|---|---|
| 🪟 Windows (x64; arm64 через эмуляцию) | установщик `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), архив `.zip` | [Установка в Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | образ диска `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Установка в macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, статический headless `.tar.xz` | [Установка в Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Установка с Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | пакет `.spk` | [Установка на Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Затем следуйте руководству по [первому запуску](https://njmule.github.io/njMule/docs/getting-started/first-run)
и при желании [проверьте загруженный файл](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Исполняемые файлы пока не имеют цифровой подписи кода: Windows SmartScreen и macOS Gatekeeper
запросят подтверждение один раз.

### Быстрый старт с Docker

Запишите пароль для веб-интерфейса в файл и запустите контейнер:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Веб-интерфейс отвечает на порту 4711 хоста: войдите с этим паролем, и откроется мастер первого
запуска. В [руководстве по Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
описаны подключение папки для завершённых загрузок, Docker Compose и теги образа.

## Документация

**[Документация njMule](https://njmule.github.io/njMule/)** (на английском языке) охватывает всё:

- **[Руководство пользователя](https://njmule.github.io/njMule/docs/intro)**: установка, импорт из
  eMule, каждый экран и параметр настольного приложения, веб-интерфейс и обратные прокси, работа
  без графического интерфейса, службы и командная строка, сеть, ваши данные, обновления,
  устранение неполадок и частые вопросы.
- **[Руководство разработчика](https://njmule.github.io/njMule/developer)**: сборка из исходного
  кода, тесты, нативные бинарные файлы, сборка пакетов, переводы, релизы и справочник
  [API удалённого управления](https://njmule.github.io/njMule/developer/api).

Исходники документации находятся в [`website/`](../website); её текст распространяется под
лицензией CC BY-SA 4.0.

## Сборка из исходного кода

С помощью [rustup](https://rustup.rs/) (который при первом запуске установит закреплённый набор
инструментов Rust) и Node.js 24 (для интерфейса Vue и Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # тесты движка на Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # командная строка
cargo xtask ui                                                      # сборка и тесты интерфейса
cargo xtask desktop-shell                                           # настольное окно
```

На странице [Building njMule](https://njmule.github.io/njMule/developer/building) описаны
зависимости, релизные сборки и создание пакетов.

## Участие в разработке

Мы рады любому вкладу: ознакомьтесь с [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
подписанные коммиты, стиль кода, pull request'ы со squash-слиянием в защищённую ветку `main`) и
[Кодексом поведения](../CODE_OF_CONDUCT.md). О порядке сообщения об уязвимостях см.
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Поддержать проект

Если njMule полезен для вас, вы можете поддержать его разработку:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Лицензия

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule — свободное программное обеспечение: вы можете распространять и/или изменять его на условиях
[GNU General Public License](../LICENSE), опубликованной Free Software Foundation, версии 3 либо
(на ваш выбор) любой более поздней версии. Программа распространяется в надежде, что она будет
полезной, но **БЕЗ КАКИХ-ЛИБО ГАРАНТИЙ**; подробности приведены в лицензии. Сторонние компоненты и
упоминание eMule перечислены в [NOTICE](../NOTICE); проект соответствует спецификации
[REUSE](https://reuse.software).

njMule — это независимая новая реализация, вдохновлённая и основанная на
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Проект не связан с проектом eMule и не
одобрен им.

## Благодарности

Большое спасибо команде eMule и всем, кто более двадцати лет вносит вклад в
[eMule](https://www.emule-project.net): их клиент поддерживает жизнь сетей eD2K и Kad, а его
открытый исходный код сделал возможным создание njMule.
