# Nest — النصوص العربية. أي مفتاح ناقص هون بينعرض بالإنجليزي من en.ftl.

app-name = Nester

## عام
cancel = إلغاء
close = إغلاق
browse = استعراض…
custom = مخصص
auto = تلقائي
unlimited = بدون حد
qty = الكمية
open-folder = افتح المجلد
from-job = حسب الشغلة
holes = { $n ->
    [one] ثقب واحد
    [two] ثقبين
    [few] { $n } ثقوب
   *[other] { $n } ثقب
}
n-parts = { $n ->
    [one] قطعة واحدة
    [two] قطعتين
    [few] { $n } قطع
   *[other] { $n } قطعة
}

## شريط الأدوات
tb-import = استيراد
tb-library = المكتبة
tb-save = حفظ
tb-fill = عبّي الفراغات
tip-fill = عبّي الفراغ الباقي على الصفائح بقطع التعبئة تبعتك
tb-nest = تعشيق
tb-stop = إيقاف
tb-improve = تحسين
tb-export = تصدير
mode-simple = بسيط
mode-advanced = متقدم
tip-import = أضف ملفات DXF
tip-import-folder = أضف مجلد فيه ملفات DXF
tip-nest = عشّق كل القطع على الصفائح
tip-stop = وقّف واحتفظ بأحسن نتيجة (Esc)
tip-improve = دوّر من جديد انطلاقاً من النتيجة الحالية وخلّي الأحسن
tip-export = صدّر ملفات DXF لليزر
tip-undo = تراجع
tip-redo = إعادة
tip-language = غيّر اللغة
tip-theme = فاتح أو غامق
tip-shortcuts = اختصارات لوحة المفاتيح
tip-settings = الإعدادات

## الشريط السريع
qb-material = المادة
qb-sheet = الصفيحة ({ $unit })
qb-sheet-qty = عدد الصفائح المتوفرة
qb-rotation = الدوران
qb-quality = الجودة
qb-spacing = المسافة بين القطع
qb-edge = هامش الحافة
qb-objective = الهدف
qb-options = خيارات
qb-smart = زوايا ذكية
qb-smart-angles = زوايا ذكية
qb-compact = ضغط آخر صفيحة
qb-pairs = تجميع أزواج
qb-mirror = السماح بالعكس
prov-material = من المادة
prov-job = لهاي الشغلة
tip-reset-material = رجّع قيمة المادة

rot-none = بدون دوران
rot-step90 = كل ⁦90°⁩
rot-step10 = كل ⁦10°⁩ (أبطأ ×9)
rot-step5 = كل ⁦5°⁩ (أبطأ ×18)
rot-step1 = كل ⁦1°⁩ (أبطأ ×90)
rot-custom = خطوة مخصصة
quality-fast = سريع (5 ث)
quality-normal = عادي (30 ث)
quality-deep = عميق (3 د)
quality-until_stop = لحد ما أوقفه
objective-fewest_sheets = أقل عدد صفائح
objective-best_remnant = أحسن باقي
objective-shortest_length = أقصر طول

## لوحة القطع
parts-title = القطع
parts-count = 
    { $parts ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $parts } قطع
       *[other] { $parts } قطعة
    } · { $pieces ->
        [one] حبة وحدة
        [two] حبتين
        [few] { $pieces } حبات
       *[other] { $pieces } حبة
    }
parts-empty = اسحب ملفات أو مجلدات DXF لهون، أو اضغط استيراد.
parts-search = ابحث عن قطعة
tip-clear = امسح كل القطع
tip-paste-qty = الصق الكميات من Excel (اسم القطعة والكمية بكل سطر)
tip-placed = المنزّل / المطلوب
tip-skip = خلّي القطعة بالقائمة بس ما تدخل بالتعشيق
tip-show-in-library = اعرضها بالمكتبة
tip-duplicate = نسخ
tip-remove = حذف
item-rotation = الدوران
item-material = المادة
item-priority = الأولوية
item-grain = اتجاه الألياف
item-skip = استبعاد
item-include = تضمين
item-facts = المساحة { $area } { $unit }² · القص { $cut } { $unit } · { $pierces ->
        [one] ثقب بداية واحد
        [two] ثقبين بداية
        [few] { $pierces } ثقوب بداية
       *[other] { $pierces } ثقب بداية
    } · { $file }
grain-none = حر
grain-0-180 = ⁦0°⁩ أو ⁦180°⁩
grain-fixed = ثابت ⁦0°⁩

## اللوحة
cv-sheet = صفيحة
cv-used = مستعمل
cv-remnant = باقي
cv-angle = الزاوية
cv-mirrored = معكوسة
cv-size = المقاس
cv-mode-parts = القطع
cv-mode-sheets = الصفائح
cv-preview = معاينة القطع
cv-stale = القطع تغيّرت بعد هاي النتيجة. اضغط تعشيق لتحديثها.
tip-zoom-in = تكبير
tip-zoom-out = تصغير
tip-fit = اعرض الكل
drop-here = أفلت للاستيراد
tip-panel-left = أظهر أو أخفِ لوحة القطع
tip-panel-right = أظهر أو أخفِ لوحة النتيجة

## شاشة البداية
empty-title = عشّق قطع DXF على الصفائح
empty-sub = استورد قطعك، اضغط تعشيق، وصدّر ملفات DXF نظيفة لليزر.
empty-files = استورد ملفات
empty-folder = استورد مجلد
empty-library = مكتبة القطع
empty-nests = التعشيقات المحفوظة
empty-step1 = استيراد DXF
empty-step2 = تعشيق
empty-step3 = تصدير
empty-recent = الأخيرة

## لوحة النتيجة
rp-job = الشغلة
rp-job-name = اسم الشغلة
rp-customer = الزبون
rp-job-line = ‏⁨{ $material }⁩ · صفيحة { $sheet } { $unit } · مسافة { $spacing } { $unit } · حافة { $edge } { $unit }
rp-nesting = عم بعشّق…
rp-improving = عم بحسّن…
rp-progress = { $t } ث من { $limit } ث · { $it } محاولة
rp-result = النتيجة
rp-no-result = ما في نتيجة لسا. اضغط تعشيق.
rp-utilization = نسبة استغلال المادة (صافي)
rp-sheets = { $n ->
        [one] صفيحة
        [two] صفيحتين
        [few] صفائح
       *[other] صفيحة
    }
rp-cut = طول القص
rp-pierces = ثقوب البداية
rp-weight = وزن القطع
rp-last-length = طول آخر صفيحة
rp-run-line = { $t } ث · { $it } محاولة
rp-validation = الفحص الدقيق
rp-val-waiting = بيشتغل لما يخلص التعشيق.
rp-val-running = عم بفحص كل صفيحة على الرسمة الأصلية…
rp-val-ok = ما في تداخل، والمسافات والهوامش مضبوطة بكل مكان.
rp-val-bad = { $n ->
    [one] لقيت مشكلة وحدة
    [two] لقيت مشكلتين
    [few] لقيت { $n } مشاكل
   *[other] لقيت { $n } مشكلة
}
rp-unplaced = ما انحطّت
rp-seed-line = البذرة { $seed }
violation-outside-sheet = قطعة برّا الصفيحة
violation-edge-margin = قطعة داخلة على هامش الحافة
violation-forbidden-zone = قطعة بمنطقة ممنوعة
violation-zone-margin = قطعة قريبة كثير من منطقة ممنوعة
violation-overlap = قطعتين راكبين على بعض
violation-spacing = قطعتين أقرب من المسافة المطلوبة
violation-guest-not-in-hole = قطعة مش كلها جوّا الفتحة
violation-bad-placement = قطعة محطوطة بشكل مش مسموح
rp-layouts = الصفائح
rp-remnant = باقي نظيف ⁦{ $l } × { $w }⁩ { $unit }
reason-too-large = أكبر من الصفيحة.
reason-rotation = بتركب بس على زاوية ⁦{ $angle }°⁩، وإعداد الدوران ما بيسمح فيها.
reason-no-sheets = خلصت الصفائح.
reason-search-ended = ما لقيت مكان قبل ما يخلص الوقت.
fix-larger-sheet = استعمل الصفيحة الأكبر
fix-allow-rotation = اسمح بأي زاوية لهاي القطعة
fix-no-limit = شيل حد عدد الصفائح
fix-deeper = عشّق وقت أطول (عميق)

## شريط الحالة
status-ready = جاهز
status-importing = عم بقرأ الملفات…
status-exporting = عم بصدّر…
status-best = 
    الأحسن: { $sheets ->
        [one] صفيحة وحدة
        [two] صفيحتين
        [few] { $sheets } صفائح
       *[other] { $sheets } صفيحة
    }، ⁦{ $util } %⁩
status-sheets = { $n ->
    [one] صفيحة وحدة
    [two] صفيحتين
    [few] { $n } صفائح
   *[other] { $n } صفيحة
}
status-valid = مفحوص
status-invalid = في مشاكل
status-unchecked = لسا ما انفحص

## إشعارات
toast-imported = 
    انضافت { $parts ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $parts } قطع
       *[other] { $parts } قطعة
    } ({ $pieces ->
        [one] حبة وحدة
        [two] حبتين
        [few] { $pieces } حبات
       *[other] { $pieces } حبة
    }).
toast-no-dxf = ما لقيت ملفات DXF هناك.
toast-nothing-to-nest = ما في إشي للتعشيق. استورد قطع أول.
toast-nest-done = 
    خلص: { $sheets ->
        [one] صفيحة وحدة
        [two] صفيحتين
        [few] { $sheets } صفائح
       *[other] { $sheets } صفيحة
    }، استغلال ⁦{ $util } %⁩.
toast-paste-none = ولا سطر من اللي لصقته طابق اسم قطعة. انسخ عمودين من Excel: اسم القطعة والكمية.
toast-paste-qty = القطع المعدّلة: { $n }{ $missed ->
    [0] .
   *[other] ؛ أسطر غير مطابقة: { $missed }.
}
toast-improve-none = ما لقيت نتيجة أحسن. النتيجة الحالية باقية.
toast-nest-failed = التعشيق ما قدر يبلش: { $e }
toast-invalid = 
    الفحص الدقيق لقى { $n ->
        [one] مشكلة وحدة
        [two] مشكلتين
        [few] { $n } مشاكل
       *[other] { $n } مشكلة
    }. التصدير ممنوع لحد ما تنحل.
toast-exported = انصدّر { $n } ملف صفائح على { $folder }.
toast-export-failed = التصدير فشل: { $e }
toast-settings-broken = ملف الإعدادات ما انقرأ ({ $e }). استعملت الافتراضي، والملف القديم محفوظ باسم settings.broken.json.
toast-library = ما قدرنا نفتح المكتبة: { $e }
toast-task-failed = فشلت مهمة بالخلفية: { $e }
toast-settings-save = ما قدرت أحفظ الإعدادات: { $e }

## نافذة الاستيراد
import-title = استيراد DXF
import-summary = 
    { $files ->
        [one] ملف واحد
        [two] ملفين
        [few] { $files } ملفات
       *[other] { $files } ملف
    } · { $parts ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $parts } قطع
       *[other] { $parts } قطعة
    } · { $pieces ->
        [one] حبة وحدة
        [two] حبتين
        [few] { $pieces } حبات
       *[other] { $pieces } حبة
    }
import-file-line = 
    { $parts ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $parts } قطع
       *[other] { $parts } قطعة
    } · { $pieces ->
        [one] حبة وحدة
        [two] حبتين
        [few] { $pieces } حبات
       *[other] { $pieces } حبة
    }
import-loading = عم بقرأ { $n } ملف كمان…
import-empty = اختار ملف من القائمة.
import-only-when-needed = اعرض هاي النافذة بس إذا في ملف بدو انتباهي
import-confirm = 
    أضف { $parts ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $parts } قطع
       *[other] { $parts } قطعة
    }
import-units = الوحدة: { $u }
import-units-assumed = الوحدة: { $u } (مفترضة، الملف ما بيحددها)
import-layers = 
    { $n ->
        [one] طبقة وحدة
        [two] طبقتين
        [few] { $n } طبقات
       *[other] { $n } طبقة
    }
import-read-error = الملف ما انقرأ: { $e }
import-parts = القطع ({ $n })
import-all = الكل
import-none = ولا وحدة
import-no-parts = ما لقيت ولا حدود مغلقة بهالملف. شوف المشاكل تحت.
import-block-part = كتلة من عدة قطع
import-issues = المشاكل والتصليحات ({ $n })
import-fixed = تصلّحت
import-layer-table = الطبقات
import-entities = { $n } عنصر
role-cut = قص
role-mark = علام
role-ignore = تجاهل
q-border = في إطار صفيحة حوالين القطع. أشيله؟
q-border-ambiguous = هاد شكله إطار صفيحة، بس ممكن يكون لوح مثقّب. أشيله؟
q-border-remove = شيل الإطار
q-border-keep = خلّيه قطعة
q-arranged = هالملف فيه { $n } قطعة مرتّبة مع بعض. أفصلهم قطع لحال؟
q-arranged-split = افصل
q-arranged-block = خلّيهم كتلة وحدة
q-open-paths = في { $n } خط مفتوح جوّا القطع. أستعملهم كعلام؟
q-open-paths-mark = علام
q-open-paths-ignore = تجاهل
q-qty-name = اسم الملف بيقول الكمية { $n }. أعتمدها؟
q-qty-name-use = اعتمد { $n }
q-qty-name-ignore = تجاهل
q-dedupe = في قطع متطابقة. أجمعهم كقطعة وحدة مع كمية؟
q-dedupe-group = اجمع
q-dedupe-separate = خلّيهم منفصلين

## نافذة التصدير
exp-title = تصدير
exp-summary = { $n ->
    [one] رح ينكتب ترتيب صفيحة واحد.
    [two] رح ينكتبوا ترتيبين صفائح.
    [few] رح ينكتب { $n } ترتيبات صفائح.
   *[other] رح ينكتب { $n } ترتيب صفائح.
}
exp-folder = المجلد
exp-pattern = أسماء الملفات
exp-example = مثال: { $name }
exp-vars = المتغيرات: {"{"}job{"}"} {"{"}customer{"}"} {"{"}material{"}"} {"{"}thk{"}"} {"{"}n{"}"} {"{"}count{"}"} {"{"}repeat{"}"} {"{"}date{"}"}
exp-format = الصيغة
exp-version = نسخة DXF
exp-version-help = R2000 بتناسب معظم برامج الليزر؛ R12 للبرامج القديمة كثير.
exp-contours = الحدود
exp-contours-help = الخطوط المغلقة بتخلي كل حد قطعة وحدة.
exp-polylines = خطوط مغلقة
exp-lines-arcs = خطوط وأقواس
exp-png = صورة PNG لكل صفيحة
exp-manifest = قائمة القطع (CSV)
exp-text = خلّي النصوص والعلام
exp-border = حدود الصفيحة على طبقة لحالها
exp-border-help = بتنكتب على طبقة SHEET، وما بتنقص.
exp-open-after = افتح المجلد بعدها
exp-block = امنع التصدير إذا الفحص لقى مشاكل
exp-block-help = مستحسن. إذا طفّيته بتطلع إشارة تحذير.
exp-block-off-warning = التصدير مسموح حتى مع التداخل. الملفات ممكن تخرّب القطع أو الماكنة.
exp-invalid = 
    الفحص الدقيق لقى { $n ->
        [one] مشكلة وحدة
        [two] مشكلتين
        [few] { $n } مشاكل
       *[other] { $n } مشكلة
    } بهالصفائح.
exp-override = صدّر على كل حال (بعرف إنه في مشاكل)
exp-stale = القطع تغيّرت بعد هاي النتيجة. الملفات رح يكون فيها النتيجة زي ما تعشّقت.
exp-go = 
    صدّر { $n ->
        [one] ملف واحد
        [two] ملفين
        [few] { $n } ملفات
       *[other] { $n } ملف
    }

## الإعدادات
settings-reset-page = رجّع هاي الصفحة للافتراضي
settings-reset-all = رجّع كل الإعدادات
tab-general = عام
tab-nesting = التعشيق
tab-import = الاستيراد
tab-export = التصدير
tab-view = العرض
tab-features = المزايا
tab-materials = المواد
tab-sheets = مقاسات الصفائح
tab-quickbar = الشريط السريع
set-language = اللغة
set-theme = المظهر
theme-dark = غامق
theme-light = فاتح
theme-system = حسب النظام
set-ui-mode = الواجهة
set-ui-mode-help = البسيط بيعرض الأساسيات؛ المتقدم بيعرض كل الخيارات.
set-ui-scale = حجم الواجهة
set-ui-scale-help = من 0.8 لـ 2.0، للشاشات الصغيرة أو عالية الدقة.
set-tooltips = التلميحات
set-file = الإعدادات محفوظة بـ { $path }
set-nest-defaults-help = هاي القيم الافتراضية للشغلات الجديدة. الشريط السريع بيغيّر الشغلة المفتوحة بس.
set-rotation-help = الخطوة الأنعم بتعشّق أحسن بس بتاخد وقت أطول.
set-quality-help = قديش يضل البحث شغّال.
set-smart-help = بيجرّب كمان الزوايا اللي بتعدّل القطع المايلة مع الصفيحة.
set-compact-help = بيدفع قطع آخر صفيحة لطرف وحدة عشان الباقي يضل قطعة نظيفة.
set-pairs-help = بيجمع القطع المتطابقة اللي بتتداخل (زي L و T) لما يكونوا كثار.
set-objective-help = شو بيعتبر أحسن لما يكون عدد الصفائح نفسه.
set-threads = خيوط المعالج
set-threads-help = 0 = كل الأنوية إلا وحدة.
set-this-job = هاي الشغلة
set-time-limit = حد الوقت (ث)
set-time-limit-help = 0 = حسب الجودة.
set-seed = البذرة
set-seed-help = ثبّتها عشان تعيد نفس النتيجة بالزبط.
set-pair-min = الأزواج من كمية
set-pair-min-help = بس القطع اللي كميتها هيك أو أكثر بتنجمع أزواج.
set-mirror-help = العكس مسموح بالشغلات الجديدة.
set-arranged = الملفات المرتّبة
set-arranged-help = ملفات فيها قطع كثيرة مرتّبة مع بعض.
set-border = إطار الصفيحة
set-border-help = مستطيل حوالين كل القطع.
set-open-paths = خطوط مفتوحة جوّا القطع
set-open-paths-help = تلقائي = علام، إيقاف = تجاهل.
set-qty-name = الكمية من اسم الملف
set-qty-name-help = مثلاً part_x5.dxf يعني 5 حبات.
set-dedupe = القطع المتطابقة
set-dedupe-help = اجمعهم كقطعة وحدة مع كمية.
set-auto-fix = تصليح مشاكل الرسمة
set-auto-fix-help = فتحات صغيرة، خطوط مكررة، تداخلات.
set-join-tol = سماحية الوصل ({ $unit })
set-join-tol-help = أطراف الخطوط الأقرب من هيك بتنوصل.
set-gap-close = سكّر الفتحات لحد ({ $unit })
set-gap-close-help = الفتحات الأكبر بنبلّغ عنها، وما بنسكّرها بالسر.
auto-auto = تلقائي
auto-ask = اسأل
auto-off = إيقاف
view-ids = أرقام القطع
view-origin = علامة نقطة الأصل
view-margins = خط هامش الحافة
view-halo = هالة المسافة
view-halo-help = شريط بعرض نص المسافة حوالين كل قطعة. لما شريطين يتلامسوا، القطعتين على أقل مسافة.
view-dead-zones = المناطق الضايعة
view-dead-zones-help = يلوّن الفراغات الضايعة والباقي المفيد على الصفيحة.
view-color = الألوان
view-color-item = لون لكل قطعة
view-color-mono = لون واحد
view-color-status = مقصوص / باقي
view-quality = جودة الرسم
view-quality-help = "منخفض" بيشيل تفاصيل للأجهزة البطيئة. "تلقائي" بيعمل هيك بس للتوزيعات الكبيرة كتير.
view-quality-high = عالي
view-quality-low = منخفض
view-gpu = كرت الشاشة
view-gpu-help = "إيقاف" بيرسم بالمعالج. بيتطبّق المرة الجاية لما تفتح البرنامج.
feat-help = طفّي اللي ما بتستعمله. الميزة المطفية بتختفي كلياً، وبياناتها بتضل محفوظة.
feat-mirror = العكس (مرآة)
feat-mirror-help = السماح بقلب القطع.
feat-grain = اتجاه الألياف
feat-grain-help = قفل بعض القطع على ⁦0°⁩ أو ⁦0°/180°⁩.
feat-marking = العلام والنصوص
feat-marking-help = خطوط الحفر والنصوص من طبقة MARK.
feat-png = صور PNG
feat-png-help = صورة لكل صفيحة للمشغّل.
feat-manifest = قائمة القطع (CSV)
feat-manifest-help = أي قطع على أي صفيحة.
feat-live-stats = إحصائيات مباشرة
feat-live-stats-help = الصفائح والاستغلال وحالة الفحص بشريط الحالة.
feat-revisions = سجل الرسمة
feat-revisions-help = رسمات القطع القديمة، وتنبيه لما تعشيق محفوظ يستعمل رسمة قديمة.
mat-help = المسافة إذا فاضية بتمشي حسب السماكة: الأكبر بين 2 مم والسماكة.
mat-name = الاسم
mat-thk = السماكة
mat-density = كغ/م³
mat-spacing = المسافة
mat-edge = الحافة
mat-add = أضف مادة
sheets-help = الطول على محور X (اتجاه تعبئة الصفائح)، والعرض على محور Y.
sheets-length = الطول ({ $unit })
sheets-width = العرض ({ $unit })
sheets-default = الافتراضي
sheets-is-default = الافتراضي
sheets-make-default = خلّيه الافتراضي
sheets-add = أضف مقاس
quick-help = اختار شو يظهر بالشريط السريع بالوضع البسيط. الوضع المتقدم بيعرض كل إشي.
qb-spacing-help = المسافة بين القطع

## الاختصارات
sc-title = اختصارات لوحة المفاتيح
sc-save = حفظ الشغلة
sc-quick-add = إضافة قطعة من المكتبة
sc-rename = إعادة تسمية (المكتبة)
sc-zoom-in = تكبير
sc-zoom-out = تصغير
sc-sheet-prev = الصفيحة السابقة
sc-sheet-next = الصفيحة التالية
sc-rotate-back = تدوير عكسي
sc-mirror = عكس
sc-lock = قفل / فك القفل
sc-swap = تبديل قطعتين
sc-change = غيّر الاختصارات
sc-help-settings = اضغط على الاختصار لتغيّره، وبعدين اضغط الزر الجديد. Esc للإلغاء، وBackspace لمسحه.
sc-press = اضغط زر…
sc-reset-all = رجّع كل الاختصارات
sc-moved = { $keys } ما عاد يعمل «{ $action }».
tab-shortcuts = الاختصارات
sc-import = استيراد ملفات
sc-import-folder = استيراد مجلد
sc-nest = تعشيق
sc-stop = إيقاف، إغلاق نافذة، إلغاء التحديد
sc-export = تصدير
sc-undo = تراجع
sc-redo = إعادة
sc-paste-qty = لصق الكميات من Excel
sc-fit = اعرض الكل
sc-delete = احذف القطعة المحددة
sc-settings = الإعدادات
import-remove-file = شيل هالملف من الاستيراد
item-name = الاسم
sc-mode = تبديل بين البسيط والمتقدم
sc-help = هاي القائمة
sc-mouse-keys = الماوس
sc-mouse = العجلة تكبّر عند المؤشر، السحب بالزر الأوسط (أو Space مع السحب) يحرك العرض، الضغط يحدد، والسحب يحرك قطعة أو يرسم مربع تحديد.

## Manual editing
edit-no-selection = اختار قطعة أول
edit-locked = القطعة مقفلة
edit-not-allowed = هالدوران مش مسموح لهاي القطعة (اضغط Alt لتتجاوز)
edit-no-room = ما في مكان فاضي إلها
edit-other-material = ما بتقدر تنقل القطعة لصفيحة من مادة تانية
edit-swap-two = اختار قطعتين بالزبط عشان تبدّلهم
edit-failed = التعديل ما زبط
ed-title = تعديل الصفائح
ed-hint = اضغط على قطعة، أو ارسم مربع حوالين عدة قطع. اسحب للتحريك.
ed-pose = x {$x}  ·  y {$y}  ·  ⁦{$a}°⁩
ed-gap = المسافة بينهما: {$d} مم
ed-rotate-ccw = تدوير
ed-rotate-cw = تدوير عكسي
ed-rotate-by = تدوير بزاوية °
ed-lock = قفل
ed-remove = إزالة
ed-mirror = عكس
ed-swap = تبديل
ed-renest-selection = إعادة تعشيق المحدد
ed-sheet = الصفيحة {$n}
ed-compact = ضغط
ed-renest-sheet = إعادة تعشيق الصفيحة
ed-lock-sheet = قفل الصفيحة
ed-unlock-sheet = فك قفل الصفيحة
ed-add-sheet = إضافة صفيحة
ed-renest = إعادة تعشيق غير المقفل
ed-measure = قياس
ed-move-to = نقل إلى صفيحة
ed-place = ضعها
ed-options = خيارات التعديل
ed-history = السجل
ed-compact-ask = أضغط الصفيحة؟
ed-yes = نعم
ed-no = لا
ed-never = لا تسألني مرة تانية
ed-auto-off = إيقاف
ed-auto-ask = اسأل
ed-auto-auto = تلقائي
sc-nudge = تحريك القطع المحددة (Shift ×10، Ctrl ÷10)
sc-push = دفع حتى التلامس
sc-rotate = تدوير
sc-compact = ضغط الصفيحة
sc-renest = إعادة تعشيق غير المقفل
sc-select-all = تحديد كل قطع الصفيحة
sc-measure = قياس
sc-zoom-selection = تكبير على المحدد
sc-alt = مع السحب: بدون التقاط ولا فحص تصادم


## Settings search, presets, first-run wizard, machine
search-settings = ابحث في الإعدادات…
search-none = ما في إعداد بطابق.
search-advanced = متقدم
preset-help = الإعداد الجاهز مجموعة إعدادات تشغيل وتصدير إلها اسم. استخدامه بغيّر الشغلة المفتوحة بس.
preset-builtin = جاهز بالبرنامج
preset-use = استخدم
preset-active = مستخدم
preset-export = صدّر لملف
preset-import = استيراد…
preset-name = اسم الإعداد الجاهز
preset-save = احفظ الحالي كإعداد جاهز
tab-presets = الإعدادات الجاهزة
tab-machine = الماكينة
wiz-title = أهلا في Nester
wiz-intro = أربع اختيارات سريعة، وبتقدر تغيّرها بعدين من الإعدادات.
wiz-machine = الماكينة
wiz-machine-help = ماكينة الخشب جاية بنسخة لاحقة.
wiz-sheet = مقاس الصفيحة المعتاد ({ $unit })
wiz-material = المادة المعتادة
wiz-skip = تخطّي
wiz-finish = ابدأ
machine-laser = ليزر
machine-help = كيف بتنكتب ملفات DXF لماكينتك.
machine-origin = نقطة الصفر
machine-origin-help = زاوية الصفيحة اللي بتصير (0, 0).
machine-rotate = لف المخرجات
machine-rotate-help = بلف الصفيحة كلها بالملف المصدَّر.
machine-layer-cut = طبقة القص
machine-layer-mark = طبقة العلام
machine-layer-sheet = طبقة حدود الصفيحة
machine-layer-invalid = اسم طبقة غير صالح في DXF؛ بضل الاسم السابق.
machine-blocks = القطع كبلوكات
machine-blocks-help = بلوك لكل قطعة، وبنحط بكل موضع.
machine-reset = رجّع إعدادات الليزر الأصلية
corner-bottom-left = أسفل اليسار
corner-bottom-right = أسفل اليمين
corner-top-left = أعلى اليسار
corner-top-right = أعلى اليمين
set-wizard = شغّل معالج الإعداد من جديد
set-prompts = رجّع كل الأسئلة
set-export-all = صدّر كل الإعدادات…
set-import-all = استورد إعدادات…
qb-preset = إعداد جاهز
preset-name-fast = سريع
preset-name-normal = عادي
preset-name-max-quality = أعلى جودة
preset-name-overnight = طول الليل
preset-pick = مخصص
toast-preset-saved = انحفظ الإعداد الجاهز.
toast-preset-imported = انضاف الإعداد الجاهز "{ $name }".
toast-settings-exported = انصدّرت الإعدادات.
toast-settings-imported = انستوردت الإعدادات.
toast-prompts-reset = الأسئلة اللي سكّتّها رح ترجع تنسأل.
toast-file-failed = ما قدرنا نستخدم الملف: { $e }
search-open = افتح

## Paste from a spreadsheet
paste-title = لصق من جدول
paste-help = حدّد شو في بكل عمود. الأسطر بتنربط بالقطع حسب الاسم.
paste-header = السطر الأول عناوين
paste-remember = لا تسألني مرة تانية للصق بنفس الأعمدة
paste-matches = أسطر مطابقة: { $n }. غير مطابقة: { $missed }.
paste-apply = تطبيق
col-ignore = غير مستخدم
col-name = اسم القطعة
col-qty = الكمية
col-priority = الأولوية
col-material = المادة

## Batch edit
batch-selected = القطع المحددة: { $n }
batch-apply = طبّق على القطع المحددة
batch-all = الكل
batch-clear = إلغاء التحديد
batch-help = ‏Ctrl+نقرة بتضيف قطعة، وShift+نقرة بتحدد مجموعة متتالية.
## About
tip-about = حول البرنامج
about-title = حول البرنامج
about-version = الإصدار
about-copyright = © 2026 Abdallah. جميع الحقوق محفوظة.
about-third-party = برمجيات الأطراف الثالثة
about-third-party-text = 
    مبني باستخدام مكونات مفتوحة المصدر، منها jagua-rs (رخصة MPL-2.0، بدون تعديل) وIced وخطوط Inter وNoto Sans Arabic وLucide.
    github.com/JeroenGar/jagua-rs
about-open-licenses = فتح نصوص التراخيص
about-no-licenses = نصوص التراخيص مرفقة مع النسخة المثبّتة والنسخة المحمولة.
search-title = نتائج البحث

## Units, provenance and the remaining settings
unit-mm = مم
unit-in = إنش
unit-now = { $unit }
unit-m = م
unit-ft = قدم
unit-kg = كغ
unit-choice-mm = مليمتر
unit-choice-inch = إنش
set-units = الوحدات
set-units-help = كيف بتنعرض وبتنكتب الأطوال. الملفات بتضل بالمليمتر، وأسماء المواد بتضل سماكتها بالمليمتر.
set-decimals = الخانات العشرية
setting-changed = متغيّر
tip-reset-default = رجّع للافتراضي
set-start-corner = زاوية البداية
set-start-corner-help = زاوية الصفيحة اللي بيبلش منها التعشيق.
set-fill-direction = اتجاه التعبئة
set-fill-direction-help = كيف بتتعبى الصفيحة.
fill-x = مع الطول
fill-y = مع العرض
set-priority-first = القطع المستعجلة أولاً
set-priority-first-help = مطفي = أولويات القطع ما بتنحسب.
set-performance = الأداء
set-keep-core = خلّي نواة فاضية
set-keep-core-help = بتضل الواجهة سلسة وقت التعشيق (لما الخيوط = 0).
set-cache = ذاكرة الأشكال (MB)
set-cache-help = ذاكرة أكتر ممكن تسرّع الشغلات الكبيرة.
set-default-units = ملفات بدون وحدة
set-default-units-help = الوحدة المفترضة لما ملف DXF ما بيحدد.
set-text-mark = استورد النص كعلام
set-text-mark-help = مطفي = النص بينتجاهل.
set-hidden-layers = اقرأ الطبقات المخفية والمجمّدة
set-auto-orient = عدّل القطع المفصولة
set-auto-orient-help = بيعدّل القطع المأخوذة من ملف مرتّب.
set-curve-tol = دقة المنحنيات ({ $unit })
set-curve-tol-help = قديش الأقواس بتلحق المنحنيات والقطوع الناقصة.
set-match-tol = سماحية تطابق القطع ({ $unit })
set-match-tol-help = الأشكال اللي فرقها أقل من هيك بتنحسب قطعة وحدة.
set-qty-pattern = نمط الكمية
set-qty-pattern-help = تعبير نمطي على اسم الملف؛ أول مجموعة هي الكمية.
set-qty-pattern-invalid = نمط غير صالح؛ بضل النمط السابق.
set-layer-rules = قواعد الطبقات
set-layer-rules-help = أول اسم بطابق هو اللي بقرر؛ باقي الطبقات قص. النجمة * يعني أي نص.
set-layer-rules-add = أضف قاعدة
exp-overwrite = إذا الملف موجود
overwrite-ask = اسأل
overwrite-replace = استبدل
overwrite-keep = خلّي التنين
overwrite-question = { $n ->
    [one] في ملف بنفس الاسم.
    [two] في ملفين بنفس الأسماء.
   *[other] في { $n } ملفات بنفس الأسماء.
}
dont-ask-again = لا تسألني كمان
set-tolerance = سماحية الفحص (µm)
set-tolerance-help = قديش بيقبل الفحص النهائي نقص عن المسافة. المنصوح 1.
set-thumbnails = صور القطع بالقائمة
mat-duplicate = في مادتين بنفس الاسم والسماكة؛ بس الأولى بتنستعمل.

## الحفظ التلقائي والاسترجاع

set-reopen-last = فتح آخر شغلة عند التشغيل
set-autosave = حفظ تلقائي
set-autosave-help = بيحتفظ بنسخة استرجاع للشغل اللي لسا ما انحفظ بالمكتبة.
set-autosave-every = { $n } ث
set-restore-work = شغل مش محفوظ بعد إغلاق مفاجئ
set-restore-work-help = رجّعه (تلقائي)، أو اسأل أول، أو ابدأ بدونه (إيقاف).
set-layout = ملف واحد لكل الصفائح
set-layout-help = بيكتب كل توزيعة صفيحة مرة وحدة، جنب بعض، بملف DXF واحد. ملف الجرد (manifest) بيحكي كم مرة تنقص كل وحدة.
restore-title = في شغل مش محفوظ
restore-question = "{ $name }" فيها تعديلات ما انحفظت. بدك ترجعها؟
restore-yes = رجّع
restore-no = تجاهل
toast-autosave-failed = فشل الحفظ التلقائي: { $e }
toast-recovery-damaged = ما قدرنا نقرا ملف الاسترجاع: { $e }

## Import problems (IMP codes, PLAN §7.2)
issue-IMP001 = الملف ما فيه وحدة قياس، استعملنا { $units }
issue-IMP002 = حجم القطع غريب ({ $size })، غالباً الوحدة غلط. التكبير المقترح { $scale }
issue-IMP003 = خط مفتوح: في فجوة { $gap } مم
issue-IMP004 = { $count ->
        [one] انشال عنصر مكرر أو متراكب واحد
        [two] انشال عنصرين مكررين أو متراكبين
        [few] انشالت { $count } عناصر مكررة أو متراكبة
       *[other] انشال { $count } عنصر مكرر أو متراكب
    }
issue-IMP005 = { $count ->
        [one] انشال عنصر واحد طوله صفر
        [two] انشال عنصرين طولهم صفر
        [few] انشالت { $count } عناصر طولها صفر
       *[other] انشال { $count } عنصر طوله صفر
    }
issue-IMP006 = خط القص بيقطع حاله
issue-IMP007 = في قطع متلامسة على خطوط مشتركة
issue-IMP008 = عناصر مش مدعومة وانتجاهلت: { $types }
issue-IMP009 = بلوك بيرجع لحاله أو متداخل كتير: { $block }
issue-IMP010 = انلقى إطار صفيحة
issue-IMP011 = { $count ->
        [one] انتجاهل عنصر علام واحد برّا كل القطع
        [two] انتجاهل عنصرين علام برّا كل القطع
        [few] انتجاهلت { $count } عناصر علام برّا كل القطع
       *[other] انتجاهل { $count } عنصر علام برّا كل القطع
    }
issue-IMP012 = قطعة صغيرة كتير ({ $size }): غالباً وسخ رسم
issue-IMP013 = { $count ->
        [one] انتجاهل عنصر واحد مش على المستوى (اتجاه البثق مش ⁦±Z⁩)
        [two] انتجاهل عنصرين مش على المستوى (اتجاه البثق مش ⁦±Z⁩)
        [few] انتجاهلت { $count } عناصر مش على المستوى (اتجاه البثق مش ⁦±Z⁩)
       *[other] انتجاهل { $count } عنصر مش على المستوى (اتجاه البثق مش ⁦±Z⁩)
    }
issue-IMP014 = { $count ->
        [one] تحوّل قوس واحد بمقياس غير متساوي لأقواس ضمن السماحية
        [two] تحوّل قوسين بمقياس غير متساوي لأقواس ضمن السماحية
        [few] تحوّلت { $count } أقواس بمقياس غير متساوي ضمن السماحية
       *[other] تحوّل { $count } قوس بمقياس غير متساوي ضمن السماحية
    }
issue-IMP015 = النص انقرا بترميز احتياطي { $codepage }
issue-IMP016 = { $count ->
        [one] خط مغلق صغير واحد جوّا قطعة: ثقب ولا نص مفكك؟
        [two] خطين مغلقين صغار جوّا قطعة: ثقوب ولا نص مفكك؟
        [few] { $count } خطوط مغلقة صغيرة جوّا قطعة: ثقوب ولا نص مفكك؟
       *[other] { $count } خط مغلق صغير جوّا قطعة: ثقوب ولا نص مفكك؟
    }
issue-IMP017 = الملف ما فيه أشكال بتنقص
issue-IMP018 = ما قدرنا نقرا الملف: { $reason }
issue-IMP019 = خط صغير كتير ما بينقص ({ $size })
issue-IMP020 = { $count ->
        [one] قطعة وحدة مطابقة بنفس المكان
        [two] قطعتين متطابقتين بنفس المكان
        [few] { $count } قطع متطابقة بنفس المكان
       *[other] { $count } قطعة متطابقة بنفس المكان
    }
issue-at-line = (سطر { $line })
issue-at-byte = (بايت { $byte })
issue-at-point = عند { $point }
issue-at-box = بالمنطقة { $box }

## Menu bar
menu-file = ملف
menu-edit = تعديل
menu-view = عرض
menu-nest = تعشيق
menu-library = المكتبة
menu-help = مساعدة
menu-export = تصدير…
menu-settings = الإعدادات…
menu-exit = خروج
menu-parts-panel = قائمة القطع الجانبية
menu-result-panel = لوحة النتيجة
menu-parts-table = جدول القطع
menu-advanced = الوضع المتقدم
menu-dark = المظهر الغامق
menu-nest-settings = إعدادات التعشيق…
menu-machine = إعدادات الماكينة…

## Parts table
tip-table = اعرض القطع كجدول
tip-panel-table = أظهر أو اخفي جدول القطع
tip-table-side = رجّع القائمة الجانبية
tip-columns = اختار الأعمدة
table-columns = الأعمدة
table-no-match = ما في إشي بيطابق البحث.
table-open-part = افتح القطعة
table-override = إعدادات خاصة للقطعة
table-left-out = مستبعدة من التعشيق
table-not-nested = لسا ما انعشّقت
table-all-placed = كل الحبات انحطّت
table-some-left = في حبات ما انحطّت
tcol-status = الحالة
tcol-picture = الصورة
tcol-code = الرمز
tcol-placed = انحطّ
tcol-left = باقي
tcol-notes = ملاحظات
