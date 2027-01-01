<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logotipo de njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — un cliente moderno e de código aberto para as redes de
    compartición de ficheiros eD2K e Kad, compatible con eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Última versión" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Estado da compilación" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Porta de calidade de SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Cobertura de SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licenza: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentación" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentación</a> ·
    <a href="#descarga">Descarga</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Características</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Vídeo de demostración</a> ·
    <a href="https://njmule.github.io/njMule/developer">Desenvolvedores</a> ·
    <a href="../CHANGELOG.md">Rexistro de cambios</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Galego</strong> — Outros idiomas (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <a href="README.da.md">Dansk</a> ·
        <a href="README.de.md">Deutsch</a> ·
        <a href="README.et.md">Eesti</a> ·
        <a href="README.es.md">Español</a> ·
        <a href="README.fr.md">Français</a> ·
        <strong>Galego</strong> ·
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
        <img alt="As transferencias da aplicación de escritorio njMule: as descargas co seu progreso, velocidade, fontes, estado e o que falta, filtradas por etiquetas, coa primeira despregada sobre as súas fontes, cada unha cun punto de cor que indica o que fai e, cando se coñece, a bandeira e o código do seu país" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Visión xeral

njMule admite eD2K e Kad 2, polo que funciona coa rede existente de eMule: os seus servidores, os
seus nodos Kad e os seus clientes. Un único motor faino funcionar todo:

- 🖥️ **Unha aplicación de escritorio** para Windows, macOS e Linux, en 36 idiomas, con temas claro,
  escuro e de alto contraste;
- 🌍 **a mesma interface na web**, protexida con contrasinal, cun convidado de só lectura;
- ⚙️ **un motor sen interface gráfica (headless)** con liña de ordes, unha API JSON de control
  remoto e o seu fluxo de eventos, para servidores, NAS, Docker e scripts;
- 📥 **a importación dun perfil de eMule**, sempre só en lectura: servidores, contactos, ficheiros
  coñecidos e compartidos, preferencias e, baixo petición, a identidade cos seus créditos e as
  descargas sen rematar.

Distribúese como executables nativos en Rust: **non hai ningún contorno de execución que instalar**.
A rede inclúe ofuscación de protocolo, IPv6, conexións entre clientes detrás dun cortalumes mediante
uTP ou QUIC, UPnP, NAT-PMP e PCP, proxies SOCKS e HTTP, vinculación a unha interface VPN e filtros
de IP. O [percorrido de características](https://njmule.github.io/njMule/docs/features) ten a lista
completa.

## Descarga

Cada paquete está na **[última versión](https://github.com/njMule/njMule/releases/latest)** (con
réplica en [SourceForge](https://sourceforge.net/projects/njmule/)), coas súas sumas de
verificación, sinatura minisign e lista de materiais de software (SBOM); a imaxe Docker está no
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistema | Paquetes | Guía |
|---|---|---|
| 🪟 Windows (x64; arm64 mediante emulación) | instalador `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), arquivo `.zip` | [Instalar en Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | imaxe de disco `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalar en macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` estático headless | [Instalar en Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalar con Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | paquete `.spk` | [Instalar en Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Despois segue o [primeiro inicio](https://njmule.github.io/njMule/docs/getting-started/first-run) e
[comproba a túa descarga](https://njmule.github.io/njMule/docs/getting-started/verify-downloads) se
o desexas. Os executables aínda non están asinados con certificado de código: Windows SmartScreen e
macOS Gatekeeper pedirán confirmación unha vez.

### Inicio rápido con Docker

Escribe un contrasinal para a interface web nun ficheiro e inicia o contedor:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

A interface web responde no porto 4711 do anfitrión: inicia sesión con ese contrasinal e abrirase o
primeiro inicio. A [guía de Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
engade un cartafol para as descargas completadas, Docker Compose e as etiquetas da imaxe.

## Documentación

A **[documentación de njMule](https://njmule.github.io/njMule/)** (en inglés) cóbreo todo:

- **[Guía de usuario](https://njmule.github.io/njMule/docs/intro)**: instalación, importación desde
  eMule, cada pantalla e opción da aplicación de escritorio, interface web e proxies inversos, uso
  sen interface gráfica, servizos e liña de ordes, rede, os teus datos, actualizacións, resolución
  de problemas e preguntas frecuentes.
- **[Guía de desenvolvemento](https://njmule.github.io/njMule/developer)**: compilación desde o
  código fonte, probas, binarios nativos, empaquetado, traducións, versións e referencia da
  [API de control remoto](https://njmule.github.io/njMule/developer/api).

As fontes da documentación están en [`website/`](../website); o seu texto está baixo CC BY-SA 4.0.

## Compilar desde o código fonte

Con [rustup](https://rustup.rs/) (que instala a cadea de ferramentas Rust fixada no primeiro uso) e
Node.js 24 (para a interface Vue e a CLI de Tauri):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # probar o motor en Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # a liña de ordes
cargo xtask ui                                                      # compilar e probar a interface
cargo xtask desktop-shell                                           # a xanela de escritorio
```

[Compilar njMule](https://njmule.github.io/njMule/developer/building) explica os requisitos previos,
as compilacións de lanzamento e o empaquetado.

## Contribuír

As contribucións son benvidas: le [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
commits asinados, estilo de código, pull requests integradas con squash nunha rama `main`
protexida) e o [Código de conduta](../CODE_OF_CONDUCT.md). Para informar dunha vulnerabilidade,
consulta [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Apoiar o proxecto

Se njMule che resulta útil, podes apoiar o seu desenvolvemento:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licenza

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule é software libre: podes redistribuílo e/ou modificalo baixo os termos da
[Licenza Pública Xeral de GNU](../LICENSE) publicada pola Free Software Foundation, xa sexa a
versión 3 da Licenza ou (á túa elección) calquera versión posterior. Distribúese coa esperanza de
que sexa útil, pero **SEN NINGUNHA GARANTÍA**; consulta a Licenza para máis detalles. Os
compoñentes de terceiros e a atribución a eMule están listados en [NOTICE](../NOTICE); o proxecto
segue a especificación [REUSE](https://reuse.software).

njMule é unha reimplementación independente inspirada e derivada de
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Non está afiliado nin avalado polo
proxecto eMule.

## Agradecementos

Moitas grazas ao equipo de eMule e a todas as persoas que contribuíron a
[eMule](https://www.emule-project.net) durante máis de vinte anos: o seu cliente mantén vivas as
redes eD2K e Kad, e o seu código aberto fixo posible njMule.
