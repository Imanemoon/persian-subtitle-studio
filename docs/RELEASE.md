# راهنمای ریلیز متن‌باز — SubSync Studio

این سند، گام‌های آماده‌سازی ریلیز عمومی در گیت‌هاب را جمع می‌کند: لایسنس،
امضای دیجیتال، پیش‌نیازهای خودکار و نکات حقوقی باندل‌ها.

## ۱) لایسنس — انتخاب شما

فایل `LICENSE` هنوز **عمداً commit نشده** — انتخابش با شماست:

| گزینه | چه معنایی دارد |
|---|---|
| **MIT** | بازترین؛ هرکس استفاده، تغییر و حتی تجاری می‌کند. متنی کوتاه. |
| **GPL-3.0** | هر کسی که کد را برد و تغییر داد، باید خودش هم متن‌باز منتشر کند. |

نکتهٔ ffmpeg: برنامه ffmpeg را **در زمان اجرا دانلود می‌کند** (باندل نمی‌کند)،
پس اجبار GPL برای کل پروژه وجود ندارد — MIT هم آزادانه ممکن است.

```
# پس از انتخاب، مثلاً MIT:
# محتوای https://opensource.org/license/mit را در LICENSE بگذارید و commit بزنید.
```

## ۲) امضای دیجیتال — حقیقت ماجرا و مسیرهای واقعی (به‌روز ۲۰۲۶)

بدون امضا، Windows SmartScreen هنگام اجرای نصاب به کاربر هشدار می‌دهد
(«Windows protected your PC» → More info → Run anyway). «رفع» کامل این
هشدار فقط با گواهی Code-Signing از یک Certificate Authority معتبر ممکن است —
**هیچ راه رایگانی برای اعتماد عمومی وجود ندارد** و گواهی self-signed
هرگز اعتماد عمومی نمی‌سازد (فقط برای تست محلی است).

وضعیت واقعی مسیرها (آذر ۱۴۰۵ / ۲۰۲۶):

| مسیر | هزینه | وضعیت فعلی |
|---|---|---|
| **Azure Artifact Signing** (نام جدید Trusted Signing) | ~$9.99/ماه | ثبت‌نام **فردی متوقف شده** است؛ سازمانی هم فقط شرکت‌های آمریکای شمالی با سابقهٔ ۳+ سال. برای توسعه‌دهندهٔ فرد فعلاً گزینه نیست. |
| **گواهی OV** (Certum / SSL.com / Sectigo و…) | ~$70–250/سال | مسیر واقعی توسعه‌دهندهٔ فرد. طبق قواعد CA/Browser Forum همهٔ گواهی‌های جدید سخت‌افزاری‌اند (توکن USB یا امضای ابری). اعتماد SmartScreen **فوری نیست** — با انباشت دانلود/نصب طی چند هفته تا چند ماه ساخته می‌شود و به‌صورت قطعی تضمین نیست. |
| **گواهی EV** | ~$250–500/سال | اعتبار SmartScreen فوری‌تر می‌گیرد، ولی نیازمند شخصیت حقوقی ثبت‌شده است. |
| بدون امضا | رایگان | هشدار SmartScreen برای کاربران می‌ماند. SHA256SUMS کنار هر ریلیز برای بررسی دستی منتشر می‌شود. |

**توصیهٔ عملی برای این پروژه:** یک گواهی OV از Certum (پلن open-source ارزان‌تر
دارد) یا SSL.com تهیه کنید؛ فایل PFX آن را به‌عنوان secret ریپو تنظیم کنید تا
ریلیز خودکار امضا شود (پایین را ببینید). تا پیش از آن، هشدار SmartScreen باقی
می‌ماند و باید صادقانه به کاربران اعلام شود — هیچ دور زدنی وجود ندارد و ندارد.

### امضای خودکار در ریلیز (release.yml)

workflow ریلیز، اگر secretهای زیر تنظیم شده باشند، بلافاصله بعد از build،
هم `persian-subtitle-studio.exe` و هم نصاب NSIS را با `scripts/sign-release.ps1`
امضا و با `signtool verify /pa /all` تأیید می‌کند و بعد checksum و Release می‌سازد:

| Secret | محتوا |
|---|---|
| `WINDOWS_SIGN_PFX_B64` | محتوای فایل PFX به‌صورت base64 (یک خط) |
| `WINDOWS_SIGN_PFX_PASSWORD` | گذرواژهٔ PFX |

timestamp همیشه روی سرور عمومی (`timestamp.digicert.com`) می‌خورد تا اعتبار
امضا پس از انقضای گواهی هم بماند. اگر secretها تنظیم نشده باشند، گام امضا با
یک پیام واضح skip می‌شود — **هیچ امضای جعلی یا self-signed در ریلیز ساخته نمی‌شود.**

### امضای محلی (خارج از CI)

```powershell
npm run tauri build
# با فایل PFX:
$env:SIGN_PFX = "C:\certs\key.pfx"
$env:SIGN_PFX_PASSWORD = "..."
.\scripts\sign-release.ps1
# یا با گواهی نصب‌شده در مخزن ویندوز:
$env:SIGN_CERT_THUMBPRINT = "<40-hex>"
.\scripts\sign-release.ps1
```

اسکریپت نسخهٔ نصاب را از `tauri.conf.json` می‌خواند (بدون هاردکد)، امضا با
`/fd sha256` + timestamp و سپس تأیید `/pa /all` انجام می‌شود. **هیچ secret ای
در repo نیست.**

### تست با self-signed (فقط برای تست محلی — کاربران اعتماد نمی‌گیرند)

```powershell
New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=SubSync Studio Test" -CertStoreLocation Cert:\CurrentUser\My
# thumbprint خروجی را در SIGN_CERT_THUMBPRINT بگذارید؛ برای import اعتماد در «Trusted People»:
Import-Certificate -FilePath <...cer> -CertStoreLocation Cert:\CurrentUser\TrustedPeople
```

## ۳) پیش‌نیازهای خودکار — چطور کار می‌کند

نصاب NSIS عمداً کوچک می‌ماند؛ بار اول که برنامه باز شود، صفحهٔ
«راه‌اندازی» می‌آید و با یک کلیک این‌ها دانلود و نصب می‌شوند:

| ابزار | منبع | نکته |
|---|---|---|
| ffmpeg + ffprobe | ریلیز تگ‌دار GitHub گyan.dev — نسخهٔ پین‌شدهٔ 8.0 | SHA256 پین‌شده در `src-tauri/src/setup/mod.rs` (FFMPEG_SHA256) |
| Python 3.11.9 + ffsubsync 0.5.1 | python.org رسمی + pip | نصب per-user بدون admin در پوشهٔ خود برنامه |
| 7-Zip | نصاب رسمی **باندل‌شده** در نصاب | نصب با UAC به Program Files |
| sub-rs | **باندل‌شده** در نصاب | باینری خود پروژه؛ پیش‌آماده می‌شود و وارد معاونت نمی‌شود |

نسخه‌ها و hashها در `src-tauri/src/setup/mod.rs` پین‌شده‌اند — برای ارتقا،
فایل جدید را دانلود، hash بگیرید و دو const را عوض کنید.

**نکتهٔ حقوقی باندل‌ها:** ffmpeg دانلود-in-time است و توزیع نمی‌شود؛ نصاب
7-Zip redistribute رسمی (LGPL) است؛ `sub-rs.exe` باینری خودِ این پروژه است —
اگر منبع آن ریپوی دیگری است، ریپوی آن را هم متن‌باز کنید یا منبع دانلود
مطمئن معرفی کنید (نوشتنش در همین سند + tauri.conf.json resources).

## ۴) ریلیز در گیت‌هاب — چک‌لیست

1. `cd frontend && npm install` (یک‌بار) و سپس از ریشه: `npm run tauri build` → نصاب در `src-tauri/target/release/bundle/nsis/`
2. امضا با `scripts/sign-release.ps1`
3. یک Release در گیت‌هاب بسازید و نصاب را به‌عنوان artifact پیوست کنید
4. در README: بج Download، اسکرین‌شات، پیش‌نیاز (Windows 10+)، توضیح صفحهٔ راه‌اندازی اول
5. اگر لایسنس را انتخاب کردید → فایل LICENSE + بخش License در README
6. CI موجود فقط unit+integration می‌راند؛ برای build خودکار ریلیز می‌توانید
   بعداً GitHub Action اضافه کنید (windows-latest + `npm run tauri build`)

## ۵) محرمانگی و امنیت

- کلید API SubSource فقط در Credential Manager ویندوز ذخیره می‌شود — هرگز
  در settings.json یا کد نیست.
- دانلودها با SHA256 پین‌شده تأیید می‌شوند؛ نصاب‌های باندل‌شده همیشه از
  resources خود نصاب می‌آیند نه از اینترنت.
- استثنای Defender فقط با کلیک صریح کاربر و پنجرهٔ UAC انجام می‌شود —
  هیچ‌چیز پشت سر کاربر elevated اجرا نمی‌شود.
