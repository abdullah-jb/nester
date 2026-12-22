# Library screen (PLAN §11.10)
lib-title = المكتبة
lib-tab-parts = القطع
lib-tab-nests = التعشيقات
lib-tip-open = المكتبة. إضافة قطعة بسرعة
lib-tip-save = حفظ الشغلة والتعشيق
lib-close = إغلاق
lib-search = ابحث بالاسم أو الرمز أو الوسوم أو الملاحظات
lib-search-nests = ابحث بالاسم أو الزبون أو المادة أو التاريخ أو القطعة
lib-add-files = إضافة ملفات
lib-add-folder = إضافة مجلد
lib-data = البيانات:
lib-backup = نسخة احتياطية الآن
lib-restore = استرجاع…
lib-package-export = تصدير حزمة
lib-package-import = استيراد حزمة
lib-settings-export = تصدير الإعدادات
lib-settings-import = استيراد الإعدادات
lib-view-all = كل القطع
lib-view-recent = المضافة حديثاً
lib-view-most-used = الأكثر استخداماً
lib-view-archived = المؤرشفة
lib-view-filler = قطع التعبئة
lib-categories = التصنيفات
lib-category = التصنيف
lib-uncategorized = بدون تصنيف
lib-new-category = تصنيف جديد
lib-merge-into = دمج مع…
lib-move-up = لفوق
lib-move-down = لتحت
lib-tags = الوسوم
lib-tags-hint = وسوم مفصولة بفواصل
lib-remove-tag = حذف الوسم
lib-rename = إعادة تسمية
lib-delete = حذف
lib-sort-recent = الأحدث
lib-sort-name = الاسم
lib-sort-code = الرمز
lib-sort-size = الحجم
lib-sort-most-used = الأكثر استخداماً
lib-grid = صور
lib-list = جدول
lib-used-any = الكل
lib-used-yes = مستخدمة بشغلة
lib-used-no = ولا مرة استخدمت
lib-size = القياس (مم)
lib-min = من
lib-max = إلى
lib-count =
    { $n ->
        [one] قطعة واحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    }
lib-empty = ما في قطع هون. أضف ملفات، أو اسحب ملفات ومجلدات DXF على النافذة.
lib-more = اعرض { $n } كمان
lib-jobs =
    { $n ->
        [one] شغلة واحدة
        [two] شغلتين
        [few] { $n } شغلات
       *[other] { $n } شغلة
    }
lib-selected = محدد { $n }
lib-add-to-job = أضف للشغلة
lib-add-tags = إضافة وسوم
lib-rename-many = تسمية جماعية
lib-duplicate = نسخ
lib-export-dxf = تصدير DXF
lib-archive = أرشفة
lib-restore-part = استرجاع
lib-delete-forever = حذف نهائي
lib-revision = النسخة { $n }
lib-code = الرمز
lib-notes = ملاحظات
lib-save = حفظ
lib-replace = استبدال الرسمة
lib-used-in = 
    مستخدمة في { $jobs ->
        [one] شغلة وحدة
        [two] شغلتين
        [few] { $jobs } شغلات
       *[other] { $jobs } شغلة
    } و{ $nests ->
        [one] تعشيق واحد
        [two] تعشيقين
        [few] { $nests } تعشيقات
       *[other] { $nests } تعشيق
    }
lib-in-job = بهاي الشغلة
lib-drop-here = اسحب القطع لهون، أو اكبس عليها مرتين.
lib-default-qty = الكمية عند الإضافة
lib-double-click = الكبسة المزدوجة
lib-status-any = كل الحالات
lib-status-draft = مسودة
lib-status-sent = انبعتت للماكينة
lib-status-partially-cut = مقصوصة جزئياً
lib-status-cut = مقصوصة
lib-no-nests = ما في تعشيقات محفوظة. عشّق شغلة واكبس Ctrl+S.
lib-nest-facts =
    { $sheets ->
        [one] صفيحة وحدة · ⁦{ $util }%⁩
        [two] صفيحتين · ⁦{ $util }%⁩
        [few] { $sheets } صفائح · ⁦{ $util }%⁩
       *[other] { $sheets } صفيحة · ⁦{ $util }%⁩
    }
lib-open = فتح
lib-repeat = تكرار ×
lib-open-now = المفتوحة هلأ: { $name }
lib-mark-cut = علّم الصفائح اللي انقصت.
lib-sheet = صفيحة { $n } (×{ $repeat }، { $parts } قطعة)
lib-remaining = عشّق الباقي
lib-save-new = حفظ كتعشيق جديد
lib-ok = تمام
lib-name = الاسم
lib-mode-replace = بحث واستبدال
lib-mode-affix = بادئة ولاحقة
lib-mode-pattern = نمط
lib-find = ابحث عن
lib-replace-with = استبدل بـ
lib-prefix = بادئة
lib-suffix = لاحقة
lib-pattern-hint = النمط: {"{"}name{"}"} {"{"}code{"}"} {"{"}category{"}"} {"{"}w{"}"} {"{"}h{"}"} {"{"}n{"}"}
lib-empty-name = الاسم ما بصير يكون فاضي.
lib-confirm-delete-category = 
    نحذف التصنيف؟ { $parts } قطعة و{ $subs } تصنيفات فرعية بتطلع مستوى لفوق. ولا قطعة بتنحذف.
lib-confirm-delete-parts = 
    نحذف { $n ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    } نهائياً؟ القطع المستخدمة بشغلة أو تعشيق بتضل.
lib-confirm-restore = نستبدل المكتبة بالملف { $file }؟ المكتبة الحالية بتنحفظ كنسخة احتياطية.
lib-quick-title = إضافة سريعة للشغلة
lib-quick-hint = الاسم أو الرمز، مثلاً: زاوية x20
lib-quick-help = الأسهم للاختيار · Enter بضيف · Esc بسكّر
lib-link-existing = موجودة بالمكتبة باسم «{ $name }»، استخدمها
lib-folder-categories = تصنيف لكل مجلد فرعي
lib-copy-name = { $name } (نسخة)
lib-unavailable = المكتبة مش متاحة.
lib-error = المكتبة: { $e }
lib-added-to-job =
    { $n ->
        [one] انضافت قطعة واحدة للشغلة
        [two] انضافت قطعتين للشغلة
        [few] انضافت { $n } قطع للشغلة
       *[other] انضافت { $n } قطعة للشغلة
    }
lib-saved = انحفظت (النسخة { $v })
lib-saved-parts = 
    انضافت { $n ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    } للمكتبة
lib-already-there = 
    { $n ->
        [one] قطعة وحدة موجودة أصلاً
        [two] قطعتين موجودين أصلاً
        [few] { $n } قطع موجودة أصلاً
       *[other] { $n } قطعة موجودة أصلاً
    } بالمكتبة
lib-nothing-to-save = عشّق الشغلة أول، بعدين احفظ.
lib-nest-first = الشغلة تغيّرت. عشّقها من جديد بعدين احفظ.
lib-newer-revision = 
    { $n ->
        [one] في قطعة وحدة إلها رسمة أحدث
        [two] في قطعتين إلهم رسمة أحدث
        [few] في { $n } قطع إلها رسمة أحدث
       *[other] في { $n } قطعة إلها رسمة أحدث
    } بالمكتبة، وهذا التعشيق ضل على القديمة.
lib-nothing-left = كل الصفائح انقصت، ما ضل إشي.
lib-code-taken = 
    انحفظت. { $n ->
        [one] في قطعة تانية
        [two] في قطعتين تانيتين
        [few] في { $n } قطع تانية
       *[other] في { $n } قطعة تانية
    } بنفس الرمز.
lib-renamed = 
    تغيّر اسم { $n ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    }
lib-new-revision = انحفظت كنسخة { $n }
lib-replace-one = الملف لازم يكون فيه قطعة وحدة بالزبط (فيه { $n }).
lib-exported-parts = 
    تصدّرت { $n ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    }
lib-backup-done = انعملت النسخة الاحتياطية
lib-restored = رجعت المكتبة
lib-package-written = انكتبت الحزمة ({ $n } عناصر)
lib-package-read = انستوردت الحزمة ({ $n } عناصر جديدة)
lib-settings-written = تصدّرت الإعدادات
lib-settings-read = انستوردت الإعدادات
lib-deleted = 
    انحذفت { $n ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    }
lib-kept-used = 
    ضلت { $n ->
        [one] قطعة وحدة
        [two] قطعتين
        [few] { $n } قطع
       *[other] { $n } قطعة
    } لأنها مستخدمة بشغلات أو تعشيقات
lib-history = سجل الرسمة
lib-history-line = النسخة { $n } · { $date } · { $size }
lib-use-this = رجّع هاي
lib-defaults = بكل شغلة
lib-may-mirror = مسموح تنعكس
lib-send = علّمها انبعتت
lib-unsend = رجّعها مسودة
lib-versions = النسخ المحفوظة
lib-version-line = نسخة { $n } · { $date } · صفائح: { $sheets }
lib-old-version = هاي نسخة قديمة. الحفظ بيخليها الأحدث.
lib-update = استعمل أحدث الرسمات وافحص من جديد
lib-place = حطها على الصفيحة
lib-place-hint = اكبس على الصفيحة لتحط القطعة. Esc بيوقف.
lib-add-nest-parts = أضف قطعه للشغلة المفتوحة
lib-added-to-job =
    { $n ->
        [one] انضافت حبة وحدة للشغلة
        [two] انضافت حبتين للشغلة
        [few] انضافت { $n } حبات للشغلة
       *[other] انضافت { $n } حبة للشغلة
    }
lib-use-nest = تعشيق: { $name }
lib-use-job = شغلة: { $name }
lib-move-to = انقل لتصنيف…
