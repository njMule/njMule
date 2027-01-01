<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logotipo de njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — un cliente moderno y de código abierto para las redes de
    intercambio de archivos eD2K y Kad, compatible con eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Última versión" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Estado de compilación" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Puerta de calidad de SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Cobertura de SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licencia: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentación" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentación</a> ·
    <a href="#descarga">Descarga</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Características</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Vídeo de demostración</a> ·
    <a href="https://njmule.github.io/njMule/developer">Desarrolladores</a> ·
    <a href="../CHANGELOG.md">Registro de cambios</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Español</strong> — Otros idiomas (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <a href="README.da.md">Dansk</a> ·
        <a href="README.de.md">Deutsch</a> ·
        <a href="README.et.md">Eesti</a> ·
        <strong>Español</strong> ·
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
        <img alt="Las transferencias de la aplicación de escritorio njMule: las descargas con su progreso, velocidad, fuentes, estado y lo que resta, filtradas por etiquetas, con la primera desplegada sobre sus fuentes, cada una con un punto de color que indica su actividad y, cuando se conoce, la bandera y el código de su país" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Descripción general

njMule es compatible con eD2K y Kad 2, por lo que funciona con la red existente de eMule: sus
servidores, sus nodos Kad y sus clientes. Un único motor lo impulsa todo:

- 🖥️ **Una aplicación de escritorio** para Windows, macOS y Linux, en 36 idiomas, con temas claro,
  oscuro y de alto contraste;
- 🌍 **la misma interfaz en la web**, protegida con contraseña, con un invitado de solo lectura;
- ⚙️ **un motor sin interfaz gráfica (headless)** con línea de comandos, una API JSON de control
  remoto y su flujo de eventos, para servidores, NAS, Docker y scripts;
- 📥 **la importación de un perfil de eMule**, siempre en modo de solo lectura: servidores,
  contactos, archivos conocidos y compartidos, preferencias y, si se solicita, la identidad con sus
  créditos y las descargas inacabadas.

Se distribuye como ejecutables nativos en Rust: **sin ningún entorno de ejecución que instalar**.
La red incluye ofuscación de protocolo, IPv6, conexiones entre clientes detrás de un cortafuegos
mediante uTP o QUIC, UPnP, NAT-PMP y PCP, proxies SOCKS y HTTP, vinculación a una interfaz VPN y
filtros de IP. El [recorrido de características](https://njmule.github.io/njMule/docs/features)
contiene la lista completa.

## Descarga

Todos los paquetes están en la **[última versión](https://github.com/njMule/njMule/releases/latest)**
(con réplica en [SourceForge](https://sourceforge.net/projects/njmule/)), junto con sus sumas de
comprobación, firma minisign y lista de componentes (SBOM); la imagen Docker está en
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistema | Paquetes | Guía |
|---|---|---|
| 🪟 Windows (x64; arm64 mediante emulación) | instalador `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), archivo `.zip` | [Instalar en Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | imagen de disco `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalar en macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` estático headless | [Instalar en Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalar con Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | paquete `.spk` | [Instalar en Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

A continuación, sigue el [primer inicio](https://njmule.github.io/njMule/docs/getting-started/first-run)
y [verifica tu descarga](https://njmule.github.io/njMule/docs/getting-started/verify-downloads) si
lo deseas. Los ejecutables aún no están firmados con certificado de código: Windows SmartScreen y
macOS Gatekeeper pedirán confirmación una sola vez.

### Inicio rápido con Docker

Escribe una contraseña para la interfaz web en un archivo y arranca el contenedor:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

La interfaz web responde en el puerto 4711 del host: inicia sesión con esa contraseña y se abrirá
el asistente de primer inicio. La
[guía de Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) explica cómo
añadir una carpeta para las descargas completadas, Docker Compose y las etiquetas de la imagen.

## Documentación

La **[documentación de njMule](https://njmule.github.io/njMule/)** (en inglés) lo cubre todo:

- **[Guía de usuario](https://njmule.github.io/njMule/docs/intro)**: instalación, importación desde
  eMule, cada pantalla y opción de la aplicación de escritorio, interfaz web y proxies inversos,
  uso sin interfaz gráfica, servicios y línea de comandos, red, tus datos, actualizaciones,
  resolución de problemas y preguntas frecuentes.
- **[Guía de desarrollador](https://njmule.github.io/njMule/developer)**: compilación desde el
  código fuente, pruebas, binarios nativos, empaquetado, traducciones, lanzamientos y referencia de
  la [API de control remoto](https://njmule.github.io/njMule/developer/api).

Las fuentes de la documentación se encuentran en [`website/`](../website); su texto está bajo
CC BY-SA 4.0.

## Compilar desde el código fuente

Con [rustup](https://rustup.rs/) (que instala la cadena de herramientas Rust fijada en el primer
uso) y Node.js 24 (para la interfaz Vue y la CLI de Tauri):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # probar el motor en Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # la línea de comandos
cargo xtask ui                                                      # compilar y probar la interfaz
cargo xtask desktop-shell                                           # la ventana de escritorio
```

[Compilar njMule](https://njmule.github.io/njMule/developer/building) explica los requisitos
previos, las compilaciones de lanzamiento y el empaquetado.

## Contribuir

Las contribuciones son bienvenidas: lee [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
commits firmados, estilo de código, pull requests integradas mediante squash en una rama `main`
protegida) y el [Código de conducta](../CODE_OF_CONDUCT.md). Para informar de una vulnerabilidad,
consulta [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Apoyar el proyecto

Si njMule te resulta útil, puedes apoyar su desarrollo:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licencia

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule es software libre: puedes redistribuirlo y/o modificarlo bajo los términos de la
[Licencia Pública General de GNU](../LICENSE) publicada por la Free Software Foundation, ya sea la
versión 3 de la Licencia o (a tu elección) cualquier versión posterior. Se distribuye con la
esperanza de que sea útil, pero **SIN NINGUNA GARANTÍA**; consulta la Licencia para más detalles.
Los componentes de terceros y la atribución a eMule figuran en [NOTICE](../NOTICE); el proyecto
sigue la especificación [REUSE](https://reuse.software).

njMule es una reimplementación independiente inspirada y derivada de
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). No está afiliado ni respaldado por el
proyecto eMule.

## Agradecimientos

Muchas gracias al equipo de eMule y a todas las personas que han contribuido a
[eMule](https://www.emule-project.net) durante más de veinte años: su cliente mantiene vivas las
redes eD2K y Kad, y su código abierto hizo posible njMule.
