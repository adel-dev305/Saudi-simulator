# Saudi Play Launcher — لانشر محاكي ألعاب سوني الشامل (PS1 • PS2 • PS3 • PS4)

لانشر موحد عالي الأداء مخصص لنظامي **Windows 10 و Windows 11 (64-bit)** مبني بمعمارية **`Tauri v2 + Rust + React (TypeScript)`** لتشغيل أجيال بلايستيشن الأربعة من واجهة عربية سينمائية واحدة بدون تعقيد.

---

## المميزات الهندسية الرئيسية

1. **دعم الأجيال الأربعة بتوليد إعدادات تلقائي (`Zero-Config`):**
   - **PS1 (`DuckStation`):** توليد تلقائي لملف `settings.ini` مع تفعيل `PGXP` ورفع الدقة حتى `4K`.
   - **PS2 (`PCSX2 Qt`):** توليد تلقائي لملف `PCSX2.ini` على واجهة `Vulkan` مع ربط يد التحكم تلقائياً.
   - **PS3 (`RPCS3`):** توليد `config.yml` مع `Async Shader Interpreter` وتثبيت صامت للنظام والحزم.
   - **PS4 (`shadPS4`):** توليد `config.toml` وربط مجلد `sys_modules` تلقائياً.

2. **نظام البايوس المدمج الجاهز (`Embedded Self-Healing BIOS`):**
   - مبرمج في [`bios_manager.rs`](crates/saudi-core/src/bios_manager.rs) لفحص وحقن ملفات النظام المدمجة داخل `src-tauri/resources/bios/{ps1..ps4}` تلقائياً عند كل إقلاع مع التحقق من بصمة `SHA-256`.

3. **درع التحميل الآمن ضد الملفات الملغمة (`5-Layer Quarantine Shield`):**
   - **الطبقة 1:** التحقق من التوقيع الرقمي `Ed25519` لفهرس الألعاب (`catalog.json`) وإجبار الاتصال عبر `HTTPS`.
   - **الطبقة 2:** التحميل المعزول داخل مجلد الحجر الصحي `quarantine/*.part_download` مع دعم استكمال الانقطاع (`HTTP Range`).
   - **الطبقة 3 (`Archive Guard`):** فحص الملفات المضغوطة بالذاكرة قبل فكها وحظر أي ملفات تنفيذية أو سكربتات (`.exe`, `.msi`, `.dll`, `.bat`, `.ps1`, `.vbs`, `.scr`, `.lnk`) ومنع ثغرات `Zip-Slip`.
   - **الطبقة 4 (`Magic Bytes + SHA-256`):** كشف وحذف أي برنامج خبيث متنكر بلاحقة لعبة (`MZ PE Header`) والتحقق من البصمة الحقيقية (`CHD` / `ISO9660` / `PKG`) ومطابقة `SHA-256`.
   - **الطبقة 5 (`Microsoft Defender Scan`):** استدعاء محرك الحماية الرسمي في ويندوز 10/11 (`MpCmdRun.exe`) لفحص الملف قبل نقله لمكتبة الألعاب.

---

## طريقة التشغيل والبناء على Windows 10 / 11

### المتطلبات الأساسية للتطوير
- **Node.js 22+**
- **Rust Stable (`x86_64-pc-windows-msvc`)** + أدوات بناء Visual Studio C++

### أوامر التشغيل
```bash
# تثبيت حزم الواجهة
npm install

# تشغيل اختبارات نواة الحماية والبايوس المدمج بلغة Rust
cd crates/saudi-core && cargo test

# تشغيل وضع التطوير الحي
npm run tauri:dev

# بناء مثبت Windows 10 & 11 النهائي (.exe NSIS + .msi)
npm run tauri:build
```

كما يقوم مسار البناء الآلي في [`.github/workflows/build-windows.yml`](.github/workflows/build-windows.yml) باختبار درع الأمان وبناء مثبتات ويندوز `.exe` و `.msi` تلقائياً على GitHub Actions.
