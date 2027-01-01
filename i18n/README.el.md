<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Λογότυπο njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — ένας σύγχρονος πελάτης ανοιχτού κώδικα για τα δίκτυα
    διαμοιρασμού αρχείων eD2K και Kad, συμβατός με το eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Τελευταία έκδοση" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Κατάσταση μεταγλώττισης" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Πύλη ποιότητας SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Κάλυψη κώδικα SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Άδεια: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Τεκμηρίωση" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Τεκμηρίωση</a> ·
    <a href="#λήψη">Λήψη</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Δυνατότητες</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Βίντεο επίδειξης</a> ·
    <a href="https://njmule.github.io/njMule/developer">Προγραμματιστές</a> ·
    <a href="../CHANGELOG.md">Ιστορικό αλλαγών</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Ελληνικά</strong> — Άλλες γλώσσες (36)</summary>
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
        <strong>Ελληνικά</strong> ·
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
        <img alt="Οι μεταφορές στην εφαρμογή υπολογιστή njMule: οι λήψεις με πρόοδο, ταχύτητα, πηγές, κατάσταση και υπόλοιπο, φιλτραρισμένες με ετικέτες, με την πρώτη ανοιγμένη στις πηγές της, καθεμία με μια χρωματιστή κουκκίδα για τη δραστηριότητά της και, όταν είναι γνωστό, τη σημαία και τον κωδικό χώρας" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Επισκόπηση

Το njMule υποστηρίζει eD2K και Kad 2, επομένως λειτουργεί με το υπάρχον δίκτυο eMule: τους
διακομιστές, τους κόμβους Kad και τους πελάτες του. Μία μόνο μηχανή εκτελεί τα πάντα:

- 🖥️ **Μια εφαρμογή υπολογιστή** για Windows, macOS και Linux, σε 36 γλώσσες, με φωτεινό, σκοτεινό
  και θέμα υψηλής αντίθεσης·
- 🌍 **η ίδια διεπαφή στον ιστό**, προστατευμένη με κωδικό πρόσβασης, με επισκέπτη μόνο για
  ανάγνωση·
- ⚙️ **μια μηχανή χωρίς γραφικό περιβάλλον (headless)** με γραμμή εντολών, JSON API
  απομακρυσμένου ελέγχου και ροή συμβάντων, για διακομιστές, NAS, Docker και σενάρια·
- 📥 **εισαγωγή προφίλ eMule**, πάντα μόνο για ανάγνωση: διακομιστές, επαφές, γνωστά και
  κοινόχρηστα αρχεία, προτιμήσεις και, κατόπιν αιτήματος, η ταυτότητα με τις πιστώσεις της και οι
  ημιτελείς λήψεις.

Διανέμεται ως εγγενή εκτελέσιμα Rust: **δεν απαιτείται εγκατάσταση runtime**. Η δικτύωση
περιλαμβάνει απόκρυψη πρωτοκόλλου, IPv6, συνδέσεις μεταξύ πελατών πίσω από τείχος προστασίας μέσω
uTP ή QUIC, UPnP, NAT-PMP και PCP, διακομιστές μεσολάβησης SOCKS και HTTP, δέσμευση σε διεπαφή
VPN και φίλτρα IP. Η [περιήγηση δυνατοτήτων](https://njmule.github.io/njMule/docs/features)
περιέχει την πλήρη λίστα.

## Λήψη

Κάθε πακέτο βρίσκεται στην **[τελευταία έκδοση](https://github.com/njMule/njMule/releases/latest)**
(με αντίγραφο στο [SourceForge](https://sourceforge.net/projects/njmule/)), μαζί με αθροίσματα
ελέγχου, υπογραφή minisign και λίστα συστατικών λογισμικού (SBOM)· η εικόνα Docker βρίσκεται στο
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Σύστημα | Πακέτα | Οδηγός |
|---|---|---|
| 🪟 Windows (x64· arm64 μέσω εξομοίωσης) | πρόγραμμα εγκατάστασης `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), αρχείο `.zip` | [Εγκατάσταση στα Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | εικόνα δίσκου `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Εγκατάσταση στο macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, στατικό headless `.tar.xz` | [Εγκατάσταση στο Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Εγκατάσταση με Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | πακέτο `.spk` | [Εγκατάσταση στο Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Στη συνέχεια ακολουθήστε την [πρώτη εκκίνηση](https://njmule.github.io/njMule/docs/getting-started/first-run)
και, αν θέλετε, [επαληθεύστε τη λήψη σας](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Τα εκτελέσιμα δεν διαθέτουν ακόμη ψηφιακή υπογραφή κώδικα: τα Windows SmartScreen και macOS
Gatekeeper θα ζητήσουν επιβεβαίωση μία φορά.

### Γρήγορη εκκίνηση με Docker

Γράψτε έναν κωδικό πρόσβασης για τη διεπαφή ιστού σε ένα αρχείο και ξεκινήστε το κοντέινερ:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Η διεπαφή ιστού απαντά στη θύρα 4711 του κεντρικού υπολογιστή: συνδεθείτε με αυτόν τον κωδικό και
θα ανοίξει ο οδηγός πρώτης εκκίνησης. Ο
[οδηγός Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) προσθέτει
φάκελο για ολοκληρωμένες λήψεις, Docker Compose και τις ετικέτες της εικόνας.

## Τεκμηρίωση

Η **[τεκμηρίωση του njMule](https://njmule.github.io/njMule/)** (στα αγγλικά) καλύπτει τα πάντα:

- **[Οδηγός χρήστη](https://njmule.github.io/njMule/docs/intro)**: εγκατάσταση, εισαγωγή από το
  eMule, κάθε οθόνη και επιλογή της εφαρμογής υπολογιστή, διεπαφή ιστού και reverse proxy, χρήση
  headless, υπηρεσίες και γραμμή εντολών, δικτύωση, τα δεδομένα σας, ενημερώσεις, αντιμετώπιση
  προβλημάτων και συχνές ερωτήσεις.
- **[Οδηγός προγραμματιστή](https://njmule.github.io/njMule/developer)**: μεταγλώττιση από πηγαίο
  κώδικα, δοκιμές, εγγενή εκτελέσιμα, πακετάρισμα, μεταφράσεις, εκδόσεις και αναφορά του
  [API απομακρυσμένου ελέγχου](https://njmule.github.io/njMule/developer/api).

Οι πηγές της τεκμηρίωσης βρίσκονται στον φάκελο [`website/`](../website)· το κείμενό της διατίθεται
με άδεια CC BY-SA 4.0.

## Μεταγλώττιση από πηγαίο κώδικα

Με [rustup](https://rustup.rs/) (που εγκαθιστά την καθορισμένη εργαλειοθήκη Rust κατά την πρώτη
χρήση) και Node.js 24 (για τη διεπαφή Vue και το Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # δοκιμή της μηχανής Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # η γραμμή εντολών
cargo xtask ui                                                      # μεταγλώττιση και δοκιμή διεπαφής
cargo xtask desktop-shell                                           # το παράθυρο υπολογιστή
```

Η σελίδα [Building njMule](https://njmule.github.io/njMule/developer/building) εξηγεί τις
προϋποθέσεις, τις εκδόσεις release και το πακετάρισμα.

## Συνεισφορά

Οι συνεισφορές είναι ευπρόσδεκτες: διαβάστε το [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional
Commits, υπογεγραμμένα commits, στυλ κώδικα, pull requests με squash merge στον προστατευμένο
κλάδο `main`) και τον [Κώδικα Δεοντολογίας](../CODE_OF_CONDUCT.md). Για να αναφέρετε μια ευπάθεια,
δείτε το [SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Υποστηρίξτε το έργο

Αν το njMule σας είναι χρήσιμο, μπορείτε να υποστηρίξετε την ανάπτυξή του:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Άδεια χρήσης

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

Το njMule είναι ελεύθερο λογισμικό: μπορείτε να το αναδιανείμετε και/ή να το τροποποιήσετε υπό τους
όρους της [Γενικής Άδειας Δημόσιας Χρήσης GNU (GPL)](../LICENSE) όπως δημοσιεύτηκε από το Free
Software Foundation, είτε την έκδοση 3 της Άδειας είτε (κατ' επιλογή σας) οποιαδήποτε μεταγενέστερη
έκδοση. Διανέμεται με την ελπίδα ότι θα είναι χρήσιμο, αλλά **ΧΩΡΙΣ ΚΑΜΙΑ ΕΓΓΥΗΣΗ**· δείτε την
Άδεια για λεπτομέρειες. Τα συστατικά τρίτων και η αναφορά στο eMule παρατίθενται στο
[NOTICE](../NOTICE)· το έργο ακολουθεί την προδιαγραφή [REUSE](https://reuse.software).

Το njMule είναι μια ανεξάρτητη επανυλοποίηση εμπνευσμένη και προερχόμενη από το
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Δεν συνδέεται με το έργο eMule ούτε
εγκρίνεται από αυτό.

## Ευχαριστίες

Πολλές ευχαριστίες στην ομάδα του eMule και σε όλους όσοι έχουν συνεισφέρει στο
[eMule](https://www.emule-project.net) για περισσότερα από είκοσι χρόνια: ο πελάτης τους κρατά
ζωντανά τα δίκτυα eD2K και Kad, και ο ανοιχτός κώδικάς του έκανε δυνατό το njMule.
