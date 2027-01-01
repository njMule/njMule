<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<!-- Synced with README.md (68cf1aeb) -->
<p align="center"><img src="../branding/njmule-icon.svg" alt="סמל njMule" width="128"></p>

<h1 align="center">njMule</h1>

<p align="center" dir="rtl">
    <strong>New Jack Mule</strong> — לקוח מודרני בקוד פתוח לרשתות שיתוף הקבצים eD2K ו-Kad,
    תואם ל-eMule.
</p>

<p align="center" dir="ltr">
    <a href="https://github.com/njMule/njMule/releases/latest"><img alt="גרסה אחרונה" src="https://img.shields.io/github/v/release/njMule/njMule?label=latest%20release&labelColor=24427A&color=F5A65B&style=flat-square"></a>
    <a href="https://github.com/njMule/njMule/actions/workflows/build.yml"><img alt="מצב בנייה" src="https://github.com/njMule/njMule/actions/workflows/build.yml/badge.svg?branch=main&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="שער איכות SonarQube Cloud" src="https://img.shields.io/sonar/quality_gate/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://sonarcloud.io/summary/new_code?id=njMule_njMule"><img alt="כיסוי בדיקות SonarQube Cloud" src="https://img.shields.io/sonar/coverage/njMule_njMule?server=https%3A%2F%2Fsonarcloud.io&logo=sonarcloud&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="../LICENSE"><img alt="רישיון: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://njmule.github.io/njMule/"><img alt="תיעוד" src="https://img.shields.io/badge/docs-njmule.github.io-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

<p align="center" dir="rtl">
    <a href="https://njmule.github.io/njMule/docs/intro">תיעוד</a> ·
    <a href="#הורדה">הורדה</a> ·
    <a href="https://njmule.github.io/njMule/docs/features">תכונות</a> ·
    <a href="https://youtu.be/dHewcuIvYJw">סרטון הדגמה</a> ·
    <a href="https://njmule.github.io/njMule/developer">למפתחים</a> ·
    <a href="../CHANGELOG.md">יומן שינויים</a>
</p>

<div align="center" dir="rtl">
<details>
    <summary>🌐 <strong>עברית</strong> — שפות נוספות (36)</summary>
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
        <a href="README.ar.md">العربية</a> ·
        <a href="README.fa.md">فارسی</a> ·
        <strong>עברית</strong> ·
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
        <img alt="מסך ההעברות ביישום שולחן העבודה njMule: הורדות עם התקדמות, מהירות, מקורות, מצב ויתרה, מסוננות לפי תגיות, כאשר הראשונה פתוחה למקורותיה — לכל מקור נקודה צבעונית המציינת פעילות ודגל וקוד מדינה כשהם ידועים" src="../.github/assets/njmule-transfers-light.png" width="880">
    </picture>
</p>

<div dir="rtl">

## סקירה כללית

njMule תומך ב-eD2K וב-Kad 2, ולכן עובד עם רשת eMule הקיימת: שרתיה, צומתי ה-Kad שלה
ולקוחותיה. מנוע אחד מפעיל הכול:

- 🖥️ **יישום שולחן עבודה** עבור Windows, macOS ו-Linux, ב-36 שפות, עם ערכות נושא בהירה, כהה
  ובניגודיות גבוהה;
- 🌍 **אותו ממשק בדפדפן**, מוגן בסיסמה, עם גישת אורח לקריאה בלבד;
- ⚙️ **מנוע ללא ממשק גרפי (headless)** עם שורת פקודה, ממשק API מבוסס JSON לשליטה מרחוק
  וזרם אירועים — לשרתים, NAS, Docker וסקריפטים;
- 📥 **ייבוא פרופיל eMule**, תמיד במצב קריאה בלבד: שרתים, אנשי קשר, קבצים מוכרים ומשותפים,
  העדפות ולפי בקשה גם הזהות עם הקרדיטים וההורדות שלא הושלמו.

היישום מופץ כקובצי הרצה טבעיים ב-Rust: **אין צורך להתקין סביבת ריצה**. שכבת הרשת כוללת
ערפול פרוטוקול, IPv6, חיבורים בין לקוחות מאחורי חומת אש דרך uTP או QUIC, תמיכה ב-UPnP,
NAT-PMP ו-PCP, שרתי פרוקסי SOCKS ו-HTTP, קישור לממשק VPN ומסנני IP. הרשימה המלאה מופיעה
ב[סיור התכונות](https://njmule.github.io/njMule/docs/features).

## הורדה

כל החבילות זמינות ב**[גרסה האחרונה](https://github.com/njMule/njMule/releases/latest)** (עם
עותק מראה ב-[SourceForge](https://sourceforge.net/projects/njmule/)), כולל סכומי ביקורת, חתימת
minisign ורשימת רכיבי תוכנה (SBOM); תמונת ה-Docker זמינה ב-
**[GitHub Container Registry](https://github.com/njMule/njMule/pkgs/container/njmule)**.

| מערכת | חבילות | מדריך |
|---|---|---|
| 🪟 Windows (x64; arm64 באמצעות אמולציה) | מתקין `.msi`, [WinGet](https://github.com/microsoft/winget-pkgs/tree/master/manifests/n/njMule/njMule), [Scoop](https://github.com/njMule/scoop-bucket), ארכיון `.zip` | [התקנה ב-Windows](https://njmule.github.io/njMule/docs/getting-started/install-windows) |
| 🍎 macOS 13+ (Apple silicon) | תמונת דיסק `.dmg`, [Homebrew](https://github.com/njMule/homebrew-tap) | [התקנה ב-macOS](https://njmule.github.io/njMule/docs/getting-started/install-macos) |
| 🐧 Linux (x64, arm64) | [FlatPark](https://flatpark.org/apps/io.github.njmule.njMule/) (Flatpak), [AUR](https://aur.archlinux.org/packages/njmule-bin) (Arch Linux), `.deb`, `.rpm`, `.flatpak`, `.tar.xz`, קובץ headless סטטי `.tar.xz` | [התקנה ב-Linux](https://njmule.github.io/njMule/docs/getting-started/install-linux) |
| 🐳 Docker (amd64, arm64) | `ghcr.io/njmule/njmule`, [Unraid](https://ca.unraid.net/apps/njmule-013xzzv0t2py4n) | [התקנה עם Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) |
| 🗄️ Synology DSM 7 (x86_64, aarch64) | חבילת `.spk` | [התקנה ב-Synology](https://njmule.github.io/njMule/docs/getting-started/install-synology) |

לאחר מכן עקבו אחר [ההפעלה הראשונה](https://njmule.github.io/njMule/docs/getting-started/first-run),
ואם תרצו [אמתו את ההורדה](https://njmule.github.io/njMule/docs/getting-started/verify-downloads).
קובצי ההרצה עדיין אינם חתומים בתעודת קוד: Windows SmartScreen ו-macOS Gatekeeper יבקשו אישור
פעם אחת.

### התחלה מהירה עם Docker

כתבו סיסמה לממשק האינטרנט בקובץ, ולאחר מכן הפעילו את הקונטיינר:

<div dir="ltr">

```bash
printf '%s\n' 'a password of 8 characters or more' > webui_password
docker run -d --name njmule -p 4662:4662/tcp -p 4672:4672/udp -p 4711:4711/tcp -v njmule:/njmule \
    -v "$PWD/webui_password:/run/secrets/njmule_webui_password:ro" ghcr.io/njmule/njmule
```

</div>

ממשק האינטרנט מאזין בפורט 4711 של המארח: התחברו עם הסיסמה הזו ואשף ההפעלה הראשונה ייפתח.
[מדריך ה-Docker](https://njmule.github.io/njMule/docs/getting-started/install-docker) מוסיף
תיקייה להורדות שהושלמו, Docker Compose ותגיות התמונה.

## תיעוד

**[התיעוד של njMule](https://njmule.github.io/njMule/)** (באנגלית) מכסה הכול:

- **[מדריך למשתמש](https://njmule.github.io/njMule/docs/intro)**: התקנה, ייבוא מ-eMule, כל מסך
  ואפשרות ביישום שולחן העבודה, ממשק האינטרנט ופרוקסי הפוך, שימוש headless, שירותים ושורת פקודה,
  רשת, הנתונים שלכם, עדכונים, פתרון תקלות ושאלות נפוצות.
- **[מדריך למפתח](https://njmule.github.io/njMule/developer)**: בנייה מקוד מקור, בדיקות, קבצים
  בינאריים טבעיים, אריזה, תרגומים, שחרורים ותיעוד
  [ה-API לשליטה מרחוק](https://njmule.github.io/njMule/developer/api).

קובצי המקור של התיעוד נמצאים ב-[`website/`](../website); הטקסט שלו מופץ תחת רישיון CC BY-SA 4.0.

## בנייה מקוד מקור

באמצעות [rustup](https://rustup.rs/) (שמתקין אוטומטית את ערכת הכלים המוצמדת של Rust בשימוש
ראשון) ו-Node.js 24 (עבור ממשק Vue ו-Tauri CLI):

<div dir="ltr">

```bash
cargo test --manifest-path njmule-engine/Cargo.toml --locked        # בדיקת מנוע ה-Rust
cargo run --manifest-path njmule-engine/Cargo.toml -- --help        # שורת הפקודה
cargo xtask ui                                                      # בנייה ובדיקה של הממשק
cargo xtask desktop-shell                                           # חלון שולחן העבודה
```

</div>

[Building njMule](https://njmule.github.io/njMule/developer/building) מסביר את דרישות הקדם,
בניות שחרור ואריזה.

## תרומה לפרויקט

תרומות מתקבלות בברכה: קראו את [CONTRIBUTING.md](../CONTRIBUTING.md) (מוסכמות Conventional
Commits, חתימת `Signed-off-by` על קומיטים, סגנון קוד ומיזוג squash של pull requests אל ענף
`main` המוגן) ואת [קוד ההתנהגות](../CODE_OF_CONDUCT.md). לדיווח על פרצת אבטחה, ראו
[SECURITY.md](../SECURITY.md).

<p dir="ltr">
    <a href="https://www.conventionalcommits.org/en/v1.0.0/"><img alt="Conventional Commits 1.0.0" src="https://img.shields.io/badge/Conventional%20Commits-1.0.0-F5A65B?logo=conventionalcommits&logoColor=white&labelColor=24427A&style=flat-square"></a>
    <a href="https://semver.org/spec/v2.0.0.html"><img alt="Semantic Versioning 2.0.0" src="https://img.shields.io/badge/SemVer-2.0.0-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="../CODE_OF_CONDUCT.md"><img alt="Contributor Covenant 2.1" src="https://img.shields.io/badge/Contributor%20Covenant-2.1-F5A65B?labelColor=24427A&style=flat-square"></a>
    <a href="https://reuse.software"><img alt="REUSE compliant" src="https://img.shields.io/badge/REUSE-compliant-F5A65B?labelColor=24427A&style=flat-square"></a>
</p>

## תמיכה בפרויקט

אם njMule מועיל לכם, ניתן לתמוך בפיתוח שלו:

<p dir="ltr">
    <a href="https://buymeacoffee.com/scoppolap"><img alt="Buy me a coffee" src="https://img.shields.io/badge/Buy%20me%20a%20coffee-F5A65B?logo=buymeacoffee&logoColor=white&labelColor=24427A&style=for-the-badge"></a>
</p>

## רישיון

Copyright (C) 2026 Salvatore Coppola and the njMule contributors.

njMule היא תוכנה חופשית: באפשרותכם להפיץ אותה מחדש ו/או לשנות אותה בכפוף לתנאי
[הרישיון הציבורי הכללי של GNU (GPL)](../LICENSE) כפי שפורסם על ידי Free Software Foundation,
בגרסה 3 של הרישיון או (לבחירתכם) בכל גרסה מאוחרת יותר. היא מופצת בתקווה שתהיה שימושית, אך
**ללא כל אחריות**; ראו את הרישיון לפרטים נוספים. רכיבי צד שלישי והייחוס ל-eMule מפורטים
ב-[NOTICE](../NOTICE); הפרויקט תואם למפרט [REUSE](https://reuse.software).

njMule הוא מימוש מחדש עצמאי בהשראת [eMule](https://www.emule-project.net) ונגזר ממנו
(GPL-2.0-or-later). הוא אינו קשור לפרויקט eMule ואינו מאושר על ידו.

## תודות

תודה רבה לצוות eMule ולכל מי שתרמו ל-[eMule](https://www.emule-project.net) במשך יותר מעשרים
שנה: הלקוח שלהם שומר על רשתות eD2K ו-Kad חיות, והקוד הפתוח שלו איפשר את הקמת njMule.

</div>
