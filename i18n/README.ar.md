<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="شعار njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center" dir="rtl">
    <strong>New Jack Mule</strong> — عميل حديث ومفتوح المصدر لشبكتَي مشاركة الملفات eD2K وKad،
    متوافق مع eMule.
</p>

<p align="center" dir="ltr">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="أحدث إصدار" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="حالة البناء" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="بوابة الجودة SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="تغطية الاختبارات SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="الرخصة: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="التوثيق" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center" dir="rtl">
    <a href="https://njmule.github.io/njMule/docs/intro">التوثيق</a> ·
    <a href="#التنزيل">التنزيل</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">الميزات</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">فيديو توضيحي</a> ·
    <a href="https://njmule.github.io/njMule/developer">للمطورين</a> ·
    <a href="../CHANGELOG.md">سجل التغييرات</a>
</p>

<div align="center" dir="rtl">
<details>
    <summary>🌐 <strong>العربية</strong> — لغات أخرى (36)</summary>
    <p align="center" dir="ltr">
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
        <a href="README.uk.md">Українська</a> ·
        <strong>العربية</strong> ·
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
        <img alt="التحويلات في تطبيق سطح المكتب njMule: التنزيلات مع التقدم والسرعة والمصادر والحالة والمتبقي، مفلترة بالوسوم، مع فتح أول تنزيل على مصادره حيث يحمل كل مصدر نقطة ملونة توضح نشاطه وعلم الدولة ورمزها عند المعرفة" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

<div dir="rtl">

## نظرة عامة

يدعم njMule بروتوكولَي eD2K وKad 2، لذلك يعمل بسلاسة مع شبكة eMule الحالية: خوادمها وعُقد Kad
وعملائها. محرك واحد يدير كل شيء:

- 🖥️ **تطبيق سطح مكتب** لأنظمة Windows وmacOS وLinux، بـ 36 لغة، مع سمات فاتحة وداكنة وعالية
  التباين؛
- 🌍 **الواجهة نفسها على الويب**، محمية بكلمة مرور، مع حساب ضيف للقراءة فقط؛
- ⚙️ **محرك بدون واجهة رسومية (headless)** بسطر أوامر وواجهة برمجة JSON للتحكم عن بُعد وتدفق
  أحداث، للخوادم وأجهزة NAS وDocker والسكربتات؛
- 📥 **استيراد ملف تعريف eMule** بوضع القراءة فقط دائماً: الخوادم وجهات الاتصال والملفات المعروفة
  والمشتركة والتفضيلات، وعند الطلب الهوية مع رصيد النقاط والتنزيلات غير المكتملة.

يُوزَّع البرنامج كملفات تنفيذية أصلية مكتوبة بلغة Rust: **لا حاجة لتثبيت أي بيئة تشغيل**. تشمل
قدرات الشبكة تعمية البروتوكول وIPv6 والاتصال بين العملاء خلف جدار الحماية عبر uTP أو QUIC، وUPnP
وNAT-PMP وPCP، ووكلاء SOCKS وHTTP، والربط بواجهة VPN، ومرشحات IP. تتضمن
[جولة الميزات](https://njmule.github.io/njMule/docs/features) القائمة الكاملة.

## التنزيل

تتوفر جميع الحزم في **[أحدث إصدار](https://github.com/njMule/njMule/releases/latest)** (مع نسخة
مرآة على [SourceForge](https://sourceforge.net/projects/njmule/))، مرفقةً بقيم التحقق وتوقيع
minisign وقائمة مكونات البرمجيات (SBOM)؛ وتتوفر صورة Docker على
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| النظام | الحزم | الدليل |
|---|---|---|
| 🪟 Windows (x64؛ arm64 عبر المحاكاة) | مثبّت `.msi`، [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule)، [Scoop](https://github.com/njMule/scoop-bucket)، أرشيف `.zip` | [التثبيت على Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | صورة قرص `.dmg`، [Homebrew](https://github.com/njMule/homebrew-tap) | [التثبيت على macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak)، [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux)، `.deb`، `.rpm`، `.flatpak`، `.tar.xz`، حزمة headless ثابتة `.tar.xz` | [التثبيت على Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`، [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [التثبيت باستخدام Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | حزمة `.spk` | [التثبيت على Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

بعد ذلك اتبع دليل [التشغيل الأول](https://njmule.github.io/njMule/docs/getting-started/first-run)،
ويمكنك [التحقق من تنزيلك](https://njmule.github.io/njMule/docs/getting-started/verify-downloads)
إن رغبت. الملفات التنفيذية غير موقّعة رقمياً بشهادة كود بعد: سيطلب Windows SmartScreen وmacOS
Gatekeeper التأكيد مرة واحدة.

### البدء السريع باستخدام Docker

اكتب كلمة مرور لواجهة الويب في ملف، ثم شغّل الحاوية:

<div dir="ltr">

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

</div>

تستجيب واجهة الويب على المنفذ 4711 في المضيف: سجّل الدخول بكلمة المرور هذه ليفتح معالج البدء الأول.
يشرح [دليل Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) إضافة
مجلد للتنزيلات المكتملة، وDocker Compose، ووسوم الصورة.

## التوثيق

يغطي **[توثيق njMule](https://njmule.github.io/njMule/)** (باللغة الإنجليزية) كل شيء:

- **[دليل المستخدم](https://njmule.github.io/njMule/docs/intro)**: التثبيت، والاستيراد من eMule،
  وكل شاشة وخيار في تطبيق سطح المكتب، وواجهة الويب والوكلاء العكسيون، والاستخدام بدون واجهة رسومية،
  والخدمات وسطر الأوامر، والشبكة، وبياناتك، والتحديثات، واستكشاف الأخطاء، والأسئلة الشائعة.
- **[دليل المطور](https://njmule.github.io/njMule/developer)**: البناء من المصدر، والاختبارات،
  والملفات الثنائية الأصلية، والتحزيم، والترجمات، والإصدارات، ومرجع
  [واجهة برمجة التحكم عن بُعد](https://njmule.github.io/njMule/developer/api).

توجد مصادر التوثيق في [`website/`](../website)؛ ونصّه مرخّص بموجب CC BY-SA 4.0.

## البناء من الشيفرة المصدرية

باستخدام [rustup](https://rustup.rs/) (الذي يثبّت سلسلة أدوات Rust المثبّتة تلقائياً عند أول
استخدام) وNode.js 24 (لواجهة Vue وأداة Tauri CLI):

<div dir="ltr">

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # اختبار محرك Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # سطر الأوامر
cargo xtask ui                                                      # بناء واختبار الواجهة
cargo xtask desktop-shell                                           # نافذة سطح المكتب
```

</div>

يشرح [Building njMule](https://njmule.github.io/njMule/developer/building) المتطلبات المسبقة،
وبناء الإصدارات، والتحزيم.

## المساهمة

المساهمات مرحب بها: اقرأ [CONTRIBUTING.md](../CONTRIBUTING.md) (التزامات Conventional Commits،
والالتزامات الموقّعة `Signed-off-by`، ونمط الشيفرة، وطلبات السحب المدمجة بـ squash في الفرع المحمي
`main`) و[مدونة قواعد السلوك](../CODE_OF_CONDUCT.md). للإبلاغ عن ثغرة أمنية، راجع
[SECURITY.md](../SECURITY.md).

<p dir="ltr">
    <a href="https://www.conventionalcommits.org/en/v1.0.0/"><img alt="Conventional Commits 1.0.0" src="https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://semver.org/spec/v2.0.0.html"><img alt="Semantic Versioning 2.0.0" src="https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="../CODE_OF_CONDUCT.md"><img alt="Contributor Covenant 2.1" src="https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://reuse.software"><img alt="REUSE compliant" src="https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

## دعم المشروع

إذا كان njMule مفيداً لك، يمكنك دعم تطويره:

<p dir="ltr">
    <a href="https://buymeacoffee.com/scoppolap"><img alt="Buy me a coffee" src="https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge"></a>
</p>

## الرخصة

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule برمجية حرة: يمكنك إعادة توزيعها و/أو تعديلها وفق شروط
[رخصة جنو العمومية (GNU General Public License)](../LICENSE) كما نشرتها مؤسسة البرمجيات الحرة
(Free Software Foundation)، سواء الإصدار 3 من الرخصة أو (وفق اختيارك) أي إصدار أحدث. يُوزّع
البرنامج على أمل أن يكون مفيداً، لكن **من دون أي ضمان**؛ راجع الرخصة لمزيد من التفاصيل. ترد
مكونات الأطراف الثالثة والإسناد إلى eMule في [NOTICE](../NOTICE)؛ ويتبع المشروع مواصفة
[REUSE](https://reuse.software).

njMule هو إعادة تنفيذ مستقلة مستلهمة ومشتقة من [eMule](https://www.emule-project.net)
(GPL-2.0-or-later). وهو غير تابع لمشروع eMule وغير معتمد منه.

## شكر وتقدير

شكراً جزيلاً لفريق eMule ولكل من ساهم في [eMule](https://www.emule-project.net) على مدى أكثر من
عشرين عاماً: يحافظ عميلهم على استمرار شبكتَي eD2K وKad، وقد جعلت شيفرته مفتوحة المصدر مشروع
njMule ممكناً.

</div>
