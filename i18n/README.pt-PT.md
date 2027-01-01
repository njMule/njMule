<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logótipo do njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — um cliente moderno e de código aberto para as redes de
    partilha de ficheiros eD2K e Kad, compatível com o eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Última versão" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Estado da compilação" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Quality gate do SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Cobertura do SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licença: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentação" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentação</a> ·
    <a href="#transferências">Transferências</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Funcionalidades</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Vídeo de demonstração</a> ·
    <a href="https://njmule.github.io/njMule/developer">Programadores</a> ·
    <a href="../CHANGELOG.md">Registo de alterações</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Português (Portugal)</strong> — Outros idiomas (36)</summary>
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
        <strong>Português (Portugal)</strong> ·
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
        <img alt="As transferências da aplicação de ambiente de trabalho njMule: as transferências com o seu progresso, velocidade, fontes, estado e restante, filtradas por etiquetas, com a primeira expandida para as suas fontes, cada uma com um ponto colorido indicando a sua atividade e, quando conhecido, a bandeira e o código do país" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Visão geral

O njMule suporta eD2K e Kad 2, funcionando com a rede eMule existente: os seus servidores, os seus
nós Kad e os seus clientes. Um único motor gere tudo:

- 🖥️ **Uma aplicação de ambiente de trabalho** para Windows, macOS e Linux, em 36 idiomas, com
  temas claro, escuro e de alto contraste;
- 🌍 **a mesma interface na web**, protegida por palavra-passe, com um convidado apenas de leitura;
- ⚙️ **um motor headless** com linha de comandos, uma API JSON de controlo remoto e o seu fluxo de
  eventos, para servidores, NAS, Docker e scripts;
- 📥 **a importação de um perfil do eMule**, sempre apenas em leitura: servidores, contactos,
  ficheiros conhecidos e partilhados, preferências e, se pedido, a identidade com os seus créditos
  e as transferências inacabadas.

É distribuído como executáveis nativos em Rust: **sem nenhum runtime para instalar**. A rede inclui
ofuscação de protocolo, IPv6, ligações entre clientes atrás de firewall sobre uTP ou QUIC, UPnP,
NAT-PMP e PCP, proxies SOCKS e HTTP, vinculação a uma interface VPN e filtros de IP. O
[guia de funcionalidades](https://njmule.github.io/njMule/docs/features) tem a lista completa.

## Transferências

Todos os pacotes estão na **[última versão](https://github.com/njMule/njMule/releases/latest)**
(com espelho no [SourceForge](https://sourceforge.net/projects/njmule/)), com as respetivas somas
de verificação, assinatura minisign e lista de componentes (SBOM); a imagem Docker está no
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Sistema | Pacotes | Guia |
|---|---|---|
| 🪟 Windows (x64; arm64 por emulação) | instalador `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), arquivo `.zip` | [Instalar no Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | imagem de disco `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Instalar no macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` estático headless | [Instalar no Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Instalar com Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | pacote `.spk` | [Instalar na Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Siga depois o [primeiro início](https://njmule.github.io/njMule/docs/getting-started/first-run) e
[verifique a sua transferência](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)
se pretender. Os executáveis ainda não estão assinados com certificado de código: o Windows
SmartScreen e o macOS Gatekeeper pedirão confirmação uma vez.

### Início rápido com Docker

Escreva uma palavra-passe para a interface web num ficheiro e inicie o contentor:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

A interface web responde na porta 4711 do anfitrião: inicie sessão com essa palavra-passe e abrir-se-á
o primeiro início. O [guia de Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
adiciona uma pasta para transferências concluídas, Docker Compose e as etiquetas da imagem.

## Documentação

A **[documentação do njMule](https://njmule.github.io/njMule/)** (em inglês) cobre tudo:

- **[Guia do utilizador](https://njmule.github.io/njMule/docs/intro)**: instalação, importação do
  eMule, cada ecrã e opção da aplicação de ambiente de trabalho, interface web e proxies inversos,
  utilização headless, serviços e linha de comandos, rede, os seus dados, atualizações, resolução
  de problemas e perguntas frequentes.
- **[Guia do programador](https://njmule.github.io/njMule/developer)**: compilação a partir do
  código-fonte, testes, binários nativos, empacotamento, traduções, lançamentos e a referência da
  [API de controlo remoto](https://njmule.github.io/njMule/developer/api).

Os ficheiros-fonte da documentação estão em [`website/`](../website); o texto está sob CC BY-SA 4.0.

## Compilar a partir do código-fonte

Com [rustup](https://rustup.rs/) (que instala a toolchain Rust fixada na primeira utilização) e
Node.js 24 (para a interface Vue e a CLI do Tauri):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # testar o motor em Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # a linha de comandos
cargo xtask ui                                                      # compilar e testar a interface
cargo xtask desktop-shell                                           # a janela de ambiente de trabalho
```

[Building njMule](https://njmule.github.io/njMule/developer/building) explica os pré-requisitos,
compilações de lançamento e empacotamento.

## Contribuir

As contribuições são bem-vindas: leia [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
commits assinados, estilo de código, pull requests integrados com squash no ramo `main` protegido)
e o [Código de Conduta](../CODE_OF_CONDUCT.md). Para comunicar uma vulnerabilidade, consulte
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Apoiar o projeto

Se o njMule lhe for útil, pode apoiar o seu desenvolvimento:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licença

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

O njMule é software livre: pode redistribuí-lo e/ou modificá-lo sob os termos da
[GNU General Public License](../LICENSE) publicada pela Free Software Foundation, na versão 3 da
Licença ou (à sua escolha) em qualquer versão posterior. É distribuído na esperança de ser útil, mas
**SEM QUALQUER GARANTIA**; consulte a Licença para mais detalhes. Os componentes de terceiros e a
atribuição ao eMule estão listados em [NOTICE](../NOTICE); o projeto segue a especificação
[REUSE](https://reuse.software).

O njMule é uma reimplementação independente inspirada e derivada do
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Não é afiliado nem aprovado pelo projeto
eMule.

## Agradecimentos

Muito obrigado à equipa do eMule e a todos os que contribuíram para o
[eMule](https://www.emule-project.net) durante mais de vinte anos: o seu cliente mantém vivas as
redes eD2K e Kad, e o seu código aberto tornou o njMule possível.
