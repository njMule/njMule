<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Logo njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — un client moderne et open source pour les réseaux de partage
    de fichiers eD2K et Kad, compatible avec eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Dernière version" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="État du build" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Quality gate SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Couverture de code SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Licence : GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Documentation" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Documentation</a> ·
    <a href="#téléchargement">Téléchargement</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Fonctionnalités</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Vidéo de démonstration</a> ·
    <a href="https://njmule.github.io/njMule/developer">Développeurs</a> ·
    <a href="../CHANGELOG.md">Journal des modifications</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Français</strong> — Autres langues (36)</summary>
    <p align="center">
        <a href="../README.md">English</a> ·
        <a href="README.ca.md">Català</a> ·
        <a href="README.cs.md">Čeština</a> ·
        <a href="README.da.md">Dansk</a> ·
        <a href="README.de.md">Deutsch</a> ·
        <a href="README.et.md">Eesti</a> ·
        <a href="README.es.md">Español</a> ·
        <strong>Français</strong> ·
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
        <img alt="Les transferts de l'application de bureau njMule : les téléchargements avec leur progression, vitesse, sources, état et volume restant, filtrés par pastilles, le premier étant déplié sur ses sources, chacune dotée d'un point coloré indiquant son activité ainsi que, lorsqu'il est connu, le drapeau et le code de son pays" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Présentation

njMule prend en charge eD2K et Kad 2, ce qui lui permet de fonctionner avec le réseau eMule
existant : ses serveurs, ses nœuds Kad et ses clients. Un seul moteur anime l'ensemble :

- 🖥️ **Une application de bureau** pour Windows, macOS et Linux, en 36 langues, avec des thèmes
  clair, sombre et à contraste élevé ;
- 🌍 **la même interface sur le web**, protégée par mot de passe, avec un accès invité en lecture
  seule ;
- ⚙️ **un moteur sans interface (headless)** doté d'une ligne de commande, d'une API JSON de
  contrôle à distance et de son flux d'événements, pour serveurs, NAS, Docker et scripts ;
- 📥 **l'importation d'un profil eMule**, toujours en lecture seule : serveurs, contacts, fichiers
  connus et partagés, préférences et, sur demande, l'identité avec ses crédits ainsi que les
  téléchargements inachevés.

Il est distribué sous forme d'exécutables Rust natifs : **aucun environnement d'exécution à
installer**. La partie réseau inclut l'obfuscation de protocole, IPv6, les connexions entre clients
derrière un pare-feu via uTP ou QUIC, UPnP, NAT-PMP et PCP, les proxys SOCKS et HTTP, la liaison à
une interface VPN et les filtres IP. Le
[tour des fonctionnalités](https://njmule.github.io/njMule/docs/features) en dresse la liste
complète.

## Téléchargement

Tous les paquets se trouvent dans la
**[dernière version](https://github.com/njMule/njMule/releases/latest)** (avec miroir sur
[SourceForge](https://sourceforge.net/projects/njmule/)), accompagnés de leurs sommes de contrôle,
d'une signature minisign et d'une nomenclature logicielle (SBOM) ; l'image Docker est publiée sur le
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Système | Paquets | Guide |
|---|---|---|
| 🪟 Windows (x64 ; arm64 via émulation) | installateur `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), archive `.zip` | [Installer sous Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | image disque `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Installer sous macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, `.tar.xz` statique headless | [Installer sous Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Installer avec Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | paquet `.spk` | [Installer sur Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Suivez ensuite le [premier démarrage](https://njmule.github.io/njMule/docs/getting-started/first-run),
et [vérifiez votre téléchargement](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)
si vous le souhaitez. Les exécutables ne sont pas encore signés par certificat : Windows SmartScreen
et macOS Gatekeeper demanderont une confirmation la première fois.

### Démarrage rapide avec Docker

Écrivez un mot de passe pour l'interface web dans un fichier, puis démarrez le conteneur :

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

L'interface web répond sur le port 4711 de l'hôte : connectez-vous avec ce mot de passe et
l'assistant de premier démarrage s'ouvre. Le
[guide Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) ajoute un
dossier pour les téléchargements terminés, Docker Compose et les étiquettes de l'image.

## Documentation

La **[documentation njMule](https://njmule.github.io/njMule/)** (en anglais) couvre l'ensemble du
projet :

- **[Guide utilisateur](https://njmule.github.io/njMule/docs/intro)** : installation, importation
  depuis eMule, chaque écran et option de l'application de bureau, interface web et proxys inverses,
  utilisation headless, services et ligne de commande, réseau, vos données, mises à jour, dépannage
  et FAQ.
- **[Guide développeur](https://njmule.github.io/njMule/developer)** : compilation depuis les
  sources, tests, binaires natifs, empaquetage, traductions, publications et référence de
  l'[API de contrôle à distance](https://njmule.github.io/njMule/developer/api).

Les sources de la documentation se trouvent dans [`website/`](../website) ; son texte est sous
licence CC BY-SA 4.0.

## Compiler depuis les sources

Avec [rustup](https://rustup.rs/) (qui installe la chaîne d'outils Rust épinglée dès la première
utilisation) et Node.js 24 (pour l'interface Vue et la CLI Tauri) :

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # tester le moteur Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # la ligne de commande
cargo xtask ui                                                      # compiler et tester l'interface
cargo xtask desktop-shell                                           # la fenêtre de bureau
```

[Compiler njMule](https://njmule.github.io/njMule/developer/building) détaille les prérequis, les
compilations de publication et l'empaquetage.

## Contribuer

Les contributions sont les bienvenues : consultez [CONTRIBUTING.md](../CONTRIBUTING.md)
(Conventional Commits, commits signés `Signed-off-by`, style de code, pull requests fusionnées par
squash sur une branche `main` protégée) ainsi que le [Code de conduite](../CODE_OF_CONDUCT.md).
Pour signaler une vulnérabilité, consultez [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Soutenir le projet

Si njMule vous est utile, vous pouvez soutenir son développement :

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Licence

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule est un logiciel libre : vous pouvez le redistribuer et/ou le modifier selon les termes de la
[Licence Publique Générale GNU](../LICENSE) publiée par la Free Software Foundation, soit la
version 3 de la Licence, soit (selon votre choix) toute version ultérieure. Il est distribué dans
l'espoir qu'il vous sera utile, mais **SANS AUCUNE GARANTIE** ; consultez la Licence pour plus de
détails. Les composants tiers et l'attribution à eMule sont listés dans [NOTICE](../NOTICE) ; le
projet respecte la spécification [REUSE](https://reuse.software).

njMule est une réimplémentation indépendante inspirée et dérivée d'[eMule](https://www.emule-project.net)
(GPL-2.0-or-later). Il n'est ni affilié au projet eMule ni approuvé par celui-ci.

## Remerciements

Un grand merci à l'équipe eMule et à toutes les personnes qui contribuent à
[eMule](https://www.emule-project.net) depuis plus de vingt ans : leur client maintient les réseaux
eD2K et Kad en vie, et son code source ouvert a rendu njMule possible.
