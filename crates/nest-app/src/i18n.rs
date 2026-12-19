//! Prototype string table (T0.6). The real i18n (Fluent, `en.ftl` / `ar.ftl`) comes with T3.7;
//! every visible string already goes through `t()` (PLAN G12).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ar,
}

impl Lang {
    pub fn other(self) -> Self {
        match self {
            Lang::En => Lang::Ar,
            Lang::Ar => Lang::En,
        }
    }
}

pub fn t(lang: Lang, key: &str) -> &'static str {
    let (en, ar) = match key {
        "app.title" => ("Nest", "Nest"),
        "app.language" => ("العربية", "English"),
        "canvas.fit" => ("Fit (F)", "ملاءمة"),
        "canvas.gpu_on" => ("Renderer: GPU", "الرسم: GPU"),
        "canvas.gpu_off" => ("Renderer: CPU", "الرسم: CPU"),
        "canvas.benchmark" => ("Benchmark 5 s", "اختبار سرعة 5 ث"),
        "panel.library" => ("Library", "المكتبة"),
        "panel.part_type" => ("Part", "قطعة"),
        "panel.properties" => ("Properties", "الخصائص"),
        "stat.placements" => ("Placements", "القطع"),
        "stat.sheets" => ("Sheets", "الصفائح"),
        "stat.zoom" => ("Zoom", "التكبير"),
        "help.canvas" => (
            "Drag to pan, wheel to zoom.",
            "اسحب للتحريك، والعجلة للتكبير.",
        ),
        "status.ready" => ("Ready", "جاهز"),
        "status.prototype" => ("UI prototype T0.6", "نموذج الواجهة T0.6"),
        "table.code" => ("Code", "الرمز"),
        "table.name" => ("Name", "الاسم"),
        "table.qty" => ("Qty", "الكمية"),
        "table.material" => ("Material", "المادة"),
        "table.rows" => ("rows", "صف"),
        _ => ("?", "?"),
    };
    match lang {
        Lang::En => en,
        Lang::Ar => ar,
    }
}
