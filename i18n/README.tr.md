<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="njMule logosu" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — eD2K ve Kad dosya paylaşım ağları için eMule ile uyumlu,
    modern ve açık kaynaklı bir istemci.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Son sürüm" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Derleme durumu" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud kalite kapısı" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="SonarQube Cloud test kapsamı" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Lisans: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Belgelendirme" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Belgelendirme</a> ·
    <a href="#paketler-ve-indirme">İndirme</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Özellikler</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Tanıtım videosu</a> ·
    <a href="https://njmule.github.io/njMule/developer">Geliştiriciler</a> ·
    <a href="../CHANGELOG.md">Değişiklik günlüğü</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Türkçe</strong> — Diğer diller (36)</summary>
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
        <strong>Türkçe</strong> ·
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
        <img alt="njMule masaüstü uygulamasındaki aktarımlar: ilerleme, hız, kaynaklar, durum ve kalan miktarla etiketlere göre filtrelenmiş indirmeler; ilki kaynaklarına açılmış, her biri etkinliği gösteren renkli nokta ile biliniyorsa ülke bayrağı ve kodunu içeriyor" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Genel bakış

njMule, eD2K ve Kad 2 protokollerini destekler; böylece mevcut eMule ağıyla — sunucuları, Kad
düğümleri ve istemcileriyle — birlikte çalışır. Her şeyi tek bir motor çalıştırır:

- 🖥️ **Masaüstü uygulaması**: Windows, macOS ve Linux için 36 dilde; açık, koyu ve yüksek
  kontrastlı temalarla;
- 🌍 **web üzerinde aynı arayüz**: parola korumalı ve salt okunur misafir erişimli;
- ⚙️ **arayüzsüz (headless) motor**: sunucular, NAS, Docker ve betikler için komut satırı, JSON
  uzaktan kontrol API'si ve olay akışı;
- 📥 **eMule profili içe aktarma**, daima salt okunur: sunucular, kişiler, bilinen ve paylaşılan
  dosyalar, tercihler ve isteğe bağlı olarak kredileriyle kimlik ile tamamlanmamış indirmeler.

Yerel Rust çalıştırılabilir dosyaları olarak dağıtılır: **kurulacak hiçbir çalışma zamanı yoktur**.
Ağ katmanı protokol gizleme, IPv6, güvenlik duvarı arkasındaki istemciler arasında uTP veya QUIC
üzerinden bağlantı, UPnP, NAT-PMP ve PCP, SOCKS ve HTTP vekil sunucuları, VPN arayüzüne bağlanma
ve IP filtrelerini içerir. Tam liste [özellik turunda](https://njmule.github.io/njMule/docs/features)
yer alır.

## Paketler ve indirme

Tüm paketler **[son sürüm](https://github.com/njMule/njMule/releases/latest)** sayfasındadır
([SourceForge](https://sourceforge.net/projects/njmule/) yansısıyla birlikte) ve sağlama
toplamlarını, minisign imzasını ve yazılım malzeme listesini (SBOM) içerir; Docker görüntüsü
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)** üzerinde
yayınlanır.

| Sistem | Paketler | Kılavuz |
|---|---|---|
| 🪟 Windows (x64; öykünme ile arm64) | `.msi` yükleyici, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), `.zip` arşivi | [Windows'a kurulum](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | `.dmg` disk görüntüsü, [Homebrew](https://github.com/njMule/homebrew-tap) | [macOS'a kurulum](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, statik headless `.tar.xz` | [Linux'a kurulum](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Docker ile kurulum](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | `.spk` paketi | [Synology'ye kurulum](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Ardından [ilk çalıştırma](https://njmule.github.io/njMule/docs/getting-started/first-run) adımlarını
izleyin ve isterseniz [indirdiğiniz dosyayı doğrulayın](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
Çalıştırılabilir dosyalar henüz kod imzalı değildir: Windows SmartScreen ve macOS Gatekeeper bir
kez onay isteyecektir.

### Docker ile hızlı başlangıç

Web arayüzü parolasını bir dosyaya yazın ve kapsayıcıyı başlatın:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Web arayüzü ana makinenin 4711 numaralı bağlantı noktasında yanıt verir: bu parolayla giriş yapın,
ilk çalıştırma sihirbazı açılacaktır.
[Docker kılavuzu](https://njmule.github.io/njMule/docs/getting-started/install-docker), tamamlanan
indirmeler için klasör eklemeyi, Docker Compose'u ve görüntü etiketlerini açıklar.

## Belgelendirme

**[njMule belgelendirmesi](https://njmule.github.io/njMule/)** (İngilizce) her konuyu kapsar:

- **[Kullanıcı kılavuzu](https://njmule.github.io/njMule/docs/intro)**: kurulum, eMule'den içe
  aktarma, masaüstü uygulamasının her ekranı ve seçeneği, web arayüzü ve ters vekil sunucular,
  headless kullanım, hizmetler ve komut satırı, ağ ayarları, verileriniz, güncellemeler, sorun
  giderme ve SSS.
- **[Geliştirici kılavuzu](https://njmule.github.io/njMule/developer)**: kaynaktan derleme,
  testler, yerel ikili dosyalar, paketleme, çeviriler, sürümler ve
  [uzaktan kontrol API'si](https://njmule.github.io/njMule/developer/api) başvurusu.

Belgelendirmenin kaynak dosyaları [`website/`](../website) dizinindedir; metni CC BY-SA 4.0
lisanslıdır.

## Kaynaktan derleme

[rustup](https://rustup.rs/) (ilk kullanımda sabitlenmiş Rust araç zincirini otomatik kurar) ve
Node.js 24 (Vue arayüzü ve Tauri CLI için) ile:

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # Rust motorunu test et
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # komut satırı
cargo xtask ui                                                      # arayüzü derle ve test et
cargo xtask desktop-shell                                           # masaüstü penceresi
```

[Building njMule](https://njmule.github.io/njMule/developer/building) ön koşulları, sürüm
derlemelerini ve paketlemeyi açıklar.

## Katkıda bulunma

Katkılarınız memnuniyetle karşılanır: [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional Commits,
imzalı commit'ler, kod stili, korumalı `main` dalına squash birleştirmeli pull request'ler) ve
[Davranış Kuralları](../CODE_OF_CONDUCT.md) belgelerini okuyun. Bir güvenlik açığı bildirmek için
[SECURITY.md](../SECURITY.md) dosyasına bakın.

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Projeyi destekleyin

njMule işinize yarıyorsa geliştirilmesine destek olabilirsiniz:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Lisans

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule özgür bir yazılımdır: Free Software Foundation tarafından yayımlanan
[GNU Genel Kamu Lisansı](../LICENSE) 3. sürümü veya (tercihinize göre) daha sonraki herhangi bir
sürümü koşulları altında yeniden dağıtabilir ve/veya değiştirebilirsiniz. Yararlı olacağı umuduyla,
ancak **HİÇBİR GARANTİ VERİLMEKSİZİN** dağıtılır; ayrıntılar için Lisansa bakın. Üçüncü taraf
bileşenler ve eMule atfı [NOTICE](../NOTICE) dosyasında listelenmiştir; proje
[REUSE](https://reuse.software) belirtimine uygundur.

njMule, [eMule](https://www.emule-project.net) (GPL-2.0-or-later) projesinden esinlenen ve türetilen
bağımsız bir yeniden gerçekleştirimdir. eMule projesiyle bağlantılı değildir ve onun tarafından
onaylanmamıştır.

## Teşekkürler

Yirmi yılı aşkın süredir [eMule](https://www.emule-project.net) projesine katkıda bulunan eMule
ekibine ve herkese çok teşekkürler: istemcileri eD2K ve Kad ağlarını canlı tutuyor ve açık kaynak
kodu njMule'yi mümkün kıldı.
