<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="Biểu trưng njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center">
    <strong>New Jack Mule</strong> — ứng dụng khách hiện đại, mã nguồn mở dành cho mạng chia sẻ
    tệp eD2K và Kad, tương thích với eMule.
</p>

<p align="center">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="Bản phát hành mới nhất" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="Trạng thái biên dịch" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Cổng chất lượng SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="Độ phủ kiểm thử SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="Giấy phép: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="Tài liệu" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center">
    <a href="https://njmule.github.io/njMule/docs/intro">Tài liệu</a> ·
    <a href="#tải-xuống">Tải xuống</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">Tính năng</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">Video giới thiệu</a> ·
    <a href="https://njmule.github.io/njMule/developer">Nhà phát triển</a> ·
    <a href="../CHANGELOG.md">Lịch sử thay đổi</a>
</p>

<div align="center">
<details>
    <summary>🌐 <strong>Tiếng Việt</strong> — Ngôn ngữ khác (36)</summary>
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
        <strong>Tiếng Việt</strong> ·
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
        <img alt="Mục truyền tải của ứng dụng máy tính njMule: các tệp đang tải xuống kèm tiến độ, tốc độ, nguồn, trạng thái và phần còn lại, lọc theo thẻ; tệp đầu tiên mở rộng danh sách nguồn, mỗi nguồn có chấm màu chỉ hoạt động cùng quốc kỳ và mã quốc gia khi có thông tin" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

## Tổng quan

njMule hỗ trợ eD2K và Kad 2, nên hoạt động trực tiếp với mạng eMule hiện có: các máy chủ, nút Kad
và ứng dụng khách. Một lõi duy nhất vận hành mọi thứ:

- 🖥️ **Ứng dụng máy tính để bàn** cho Windows, macOS và Linux, hỗ trợ 36 ngôn ngữ, với giao diện
  sáng, tối và độ tương phản cao;
- 🌍 **cùng giao diện trên trình duyệt web**, bảo vệ bằng mật khẩu, có chế độ khách chỉ đọc;
- ⚙️ **lõi không giao diện (headless)** có dòng lệnh, API điều khiển từ xa JSON và luồng sự kiện,
  dành cho máy chủ, NAS, Docker và kịch bản tự động;
- 📥 **nhập hồ sơ eMule**, luôn ở chế độ chỉ đọc: máy chủ, danh bạ, tệp đã biết và đang chia sẻ,
  tùy chọn cấu hình và, nếu yêu cầu, danh tính cùng điểm tín dụng và các tệp tải chưa hoàn tất.

Phân phối dưới dạng tệp thực thi Rust gốc: **không cần cài đặt môi trường chạy (runtime)**. Phần
mạng hỗ trợ làm rối giao thức, IPv6, kết nối giữa các máy sau tường lửa qua uTP hoặc QUIC, UPnP,
NAT-PMP và PCP, proxy SOCKS và HTTP, gắn vào giao diện VPN và bộ lọc IP. Xem danh sách đầy đủ tại
[giới thiệu tính năng](https://njmule.github.io/njMule/docs/features).

## Tải xuống

Mọi gói cài đặt đều nằm ở **[bản phát hành mới nhất](https://github.com/njMule/njMule/releases/latest)**
(có bản sao lưu trên [SourceForge](https://sourceforge.net/projects/njmule/)), kèm mã kiểm tra
(checksum), chữ ký minisign và danh mục thành phần phần mềm (SBOM); ảnh Docker có trên
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| Hệ điều hành | Gói cài đặt | Hướng dẫn |
|---|---|---|
| 🪟 Windows (x64; arm64 qua mô phỏng) | trình cài đặt `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), tệp nén `.zip` | [Cài đặt trên Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | ảnh đĩa `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [Cài đặt trên macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, bản headless tĩnh `.tar.xz` | [Cài đặt trên Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [Cài đặt với Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | gói `.spk` | [Cài đặt trên Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

Tiếp theo, xem [lần chạy đầu tiên](https://njmule.github.io/njMule/docs/getting-started/first-run)
và [kiểm tra tệp tải về](https://njmule.github.io/njMule/docs/getting-started/verify-downloads) nếu
bạn muốn. Các tệp thực thi hiện chưa được ký mã: Windows SmartScreen và macOS Gatekeeper sẽ hỏi xác
nhận một lần.

### Khởi chạy nhanh với Docker

Ghi mật khẩu cho giao diện web vào một tệp, sau đó khởi chạy container:

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

Giao diện web phản hồi trên cổng 4711 của máy chủ: đăng nhập bằng mật khẩu đó để mở trình hướng dẫn
khởi động lần đầu. [Hướng dẫn Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker)
bổ sung cách gắn thư mục cho tệp tải xong, Docker Compose và các thẻ (tag) của ảnh.

## Tài liệu

**[Tài liệu njMule](https://njmule.github.io/njMule/)** (bằng tiếng Anh) trình bày đầy đủ mọi phần:

- **[Hướng dẫn người dùng](https://njmule.github.io/njMule/docs/intro)**: cài đặt, nhập từ eMule,
  từng màn hình và tùy chọn của ứng dụng máy tính, giao diện web và reverse proxy, chạy headless,
  dịch vụ và dòng lệnh, mạng, dữ liệu của bạn, cập nhật, xử lý sự cố và câu hỏi thường gặp.
- **[Hướng dẫn nhà phát triển](https://njmule.github.io/njMule/developer)**: biên dịch từ mã nguồn,
  kiểm thử, tệp nhị phân gốc, đóng gói, bản dịch, phát hành và tài liệu tham chiếu
  [API điều khiển từ xa](https://njmule.github.io/njMule/developer/api).

Mã nguồn tài liệu nằm trong thư mục [`website/`](../website); phần văn bản được cấp phép theo
CC BY-SA 4.0.

## Biên dịch từ mã nguồn

Với [rustup](https://rustup.rs/) (tự động cài bộ công cụ Rust đã ghim khi dùng lần đầu) và
Node.js 24 (cho giao diện Vue và Tauri CLI):

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # kiểm thử lõi Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # dòng lệnh
cargo xtask ui                                                      # biên dịch và kiểm thử giao diện
cargo xtask desktop-shell                                           # cửa sổ máy tính để bàn
```

[Building njMule](https://njmule.github.io/njMule/developer/building) giải thích các điều kiện tiên
quyết, bản dựng phát hành và cách đóng gói.

## Đóng góp

Mọi đóng góp đều được hoan nghênh: vui lòng đọc [CONTRIBUTING.md](../CONTRIBUTING.md) (Conventional
Commits, commit có ký `Signed-off-by`, quy chuẩn mã, pull request gộp theo kiểu squash vào nhánh
`main` được bảo vệ) và [Quy tắc ứng xử](../CODE_OF_CONDUCT.md). Để báo cáo lỗ hổng bảo mật, xem
[SECURITY.md](../SECURITY.md).

[![Conventional Commits 1.0.0](https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square)](https://www.conventionalcommits.org/en/v1.0.0/)
[![Semantic Versioning 2.0.0](https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square)](https://semver.org/spec/v2.0.0.html)
[![Contributor Covenant 2.1](https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square)](../CODE_OF_CONDUCT.md)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square)](https://reuse.software)

## Ủng hộ dự án

Nếu njMule hữu ích với bạn, bạn có thể ủng hộ quá trình phát triển dự án:

[![Buy me a coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge)](https://buymeacoffee.com/scoppolap)

## Giấy phép

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule là phần mềm tự do: bạn có thể phân phối lại và/hoặc sửa đổi theo các điều khoản của
[Giấy phép Công cộng GNU (GPL)](../LICENSE) do Free Software Foundation phát hành, phiên bản 3
hoặc (tùy bạn chọn) bất kỳ phiên bản nào mới hơn. Phần mềm được phân phối với hy vọng sẽ hữu ích,
nhưng **KHÔNG CÓ BẤT KỲ BẢO ĐẢM NÀO**; xem Giấy phép để biết chi tiết. Các thành phần bên thứ ba và
ghi công cho eMule được liệt kê trong [NOTICE](../NOTICE); dự án tuân thủ chuẩn
[REUSE](https://reuse.software).

njMule là một bản triển khai lại độc lập, lấy cảm hứng và phát triển từ
[eMule](https://www.emule-project.net) (GPL-2.0-or-later). Dự án không liên kết và không được dự án
eMule bảo trợ.

## Lời cảm ơn

Xin chân thành cảm ơn đội ngũ eMule và tất cả những người đã đóng góp cho
[eMule](https://www.emule-project.net) trong suốt hơn hai mươi năm qua: ứng dụng khách của họ giữ
cho mạng eD2K và Kad luôn hoạt động, và mã nguồn mở của nó đã giúp njMule trở thành hiện thực.
