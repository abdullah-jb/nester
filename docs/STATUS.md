# حالة المشروع (STATUS)

> هذا الملف يُحدَّث بعد كل مهمة. آخر تحديث: 2026-12-19 — جلسة العمل الذاتي (فرع `work/autonomous-run`).

## الفحوصات الأولية (Preflight)

| # | الفحص | النتيجة |
|---|---|---|
| 1 | المستودع مربوط بالجلسة | ✅ أنشأت المستودع الخاص `abdullah-jb/nester` وربطته بالجلسة والمشروع. `git remote -v` → `https://github.com/abdullah-jb/nester` |
| 2 | صلاحية الـ push | ✅ رفعت `main` (فيه PLAN.md و CLAUDE.md) وأنشأت الفرع `work/autonomous-run` ورفعته بنجاح |
| 3 | PLAN.md و CLAUDE.md في جذر المستودع | ✅ |
| 4 | أدوات Rust | ✅ `cargo 1.97.0` و `rustc 1.97.0` (stable). ثبّت حزم النظام اللازمة لواجهة Iced على لينكس (xkbcommon, wayland, vulkan, fontconfig) و `cargo-deny` |
| 5 | CI يبني نسخة ويندوز | ✅ أول تشغيل لـ CI نجح: لينكس (fmt, clippy, test) + cargo deny + ويندوز (test + بناء release ورفع `nest-cli.exe` و `nest-app.exe` كـ artifact اسمه `nest-windows-x64`) |

## المهام

| المهمة | الحالة | ملاحظات |
|---|---|---|
| T0.1 | ✅ | هيكل المشروع (8 crates)، Rust 1.97.0 مثبّت، سياسة الرخص، CI لينكس وويندوز |
| T0.2 | ✅ | مولّد ملفات DXF تجريبية: 36 حالة (R12، R2000، binary، ترميز عربي 1256…) مع ملف توقعات لكل واحدة، وتأكدت منها بمكتبة ezdxf المستقلة |

## قرارات أخذتها بالنيابة عنك
- اسم المستودع: `nester` (خاص).
- يتم العمل على الفرع `work/autonomous-run`؛ الفرع `main` فيه فقط الخطة. لما توافق على الشغل بندمجه في `main`.
