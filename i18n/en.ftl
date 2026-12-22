# Nest — English UI strings (PLAN G12). Arabic lives in ar.ftl; a missing Arabic key falls back to this file.
# Keys are grouped by screen. Sentence case, short, verbs on buttons (PLAN §11.9).

app-name = Nester

## Common
cancel = Cancel
close = Close
browse = Browse…
custom = custom
auto = auto
unlimited = unlimited
qty = Qty
open-folder = Open folder
from-job = Job default
holes = { $n ->
    [one] 1 hole
   *[other] { $n } holes
}
n-parts = { $n ->
    [one] 1 part
   *[other] { $n } parts
}

## Toolbar
tb-import = Import
tb-library = Library
tb-save = Save
tb-fill = Fill gaps
tip-fill = Fill the free space of these sheets with your filler parts
tb-nest = Nest
tb-stop = Stop
tb-improve = Improve
tb-export = Export
mode-simple = Simple
mode-advanced = Advanced
tip-import = Add DXF files
tip-import-folder = Add a folder of DXF files
tip-nest = Nest all parts on sheets
tip-stop = Stop and keep the best result (Esc)
tip-improve = Search again from the current result and keep the better one
tip-export = Export DXF files for the laser
tip-undo = Undo
tip-redo = Redo
tip-language = Switch language
tip-theme = Light or dark theme
tip-shortcuts = Keyboard shortcuts
tip-settings = Settings

## Quick bar
qb-material = Material
qb-sheet = Sheet ({ $unit })
qb-sheet-qty = Sheets available
qb-rotation = Rotation
qb-quality = Quality
qb-spacing = Spacing
qb-edge = Edge margin
qb-objective = Goal
qb-options = Options
qb-smart = Smart angles
qb-smart-angles = Smart angles
qb-compact = Compact last sheet
qb-pairs = Pair parts
qb-mirror = Allow mirror
prov-material = from material
prov-job = this job
tip-reset-material = Back to the material's value

rot-none = No rotation
rot-step90 = Every 90°
rot-step10 = Every 10° (slower ×9)
rot-step5 = Every 5° (slower ×18)
rot-step1 = Every 1° (slower ×90)
rot-custom = Custom step
quality-fast = Fast (5 s)
quality-normal = Normal (30 s)
quality-deep = Deep (3 min)
quality-until_stop = Until I stop
objective-fewest_sheets = Fewest sheets
objective-best_remnant = Best remnant
objective-shortest_length = Shortest length

## Parts panel
parts-title = Parts
parts-count =
    { $parts ->
        [one] { $parts } part
       *[other] { $parts } parts
    } · { $pieces ->
        [one] { $pieces } piece
       *[other] { $pieces } pieces
    }
parts-empty = Drag DXF files or folders here, or click Import.
parts-search = Search parts
tip-clear = Remove all parts
tip-paste-qty = Paste quantities from Excel (part name and quantity per row)
tip-placed = Placed / required
tip-skip = Keep the part in the list but leave it out of nesting
tip-show-in-library = Show in the library
tip-duplicate = Duplicate
tip-remove = Remove
item-rotation = Rotation
item-material = Material
item-priority = Priority
item-grain = Grain
item-skip = Leave out
item-include = Include
item-facts = Area { $area } { $unit }² · cut { $cut } { $unit } · { $pierces ->
        [one] 1 pierce
       *[other] { $pierces } pierces
    } · { $file }
grain-none = Free
grain-0-180 = 0° or 180°
grain-fixed = Fixed 0°

## Canvas
cv-sheet = Sheet
cv-used = used
cv-remnant = remnant
cv-angle = Angle
cv-mirrored = mirrored
cv-size = Size
cv-mode-parts = Parts
cv-mode-sheets = Sheets
cv-preview = Parts preview
cv-stale = The parts changed since this result. Press Nest to update it.
tip-zoom-in = Zoom in
tip-zoom-out = Zoom out
tip-fit = Fit everything
drop-here = Drop to import
tip-panel-left = Show or hide the parts panel
tip-panel-right = Show or hide the result panel

## Start screen
empty-title = Nest DXF parts on sheets
empty-sub = Import your parts, press Nest, export clean DXF files for the laser.
empty-files = Import files
empty-folder = Import a folder
empty-library = Parts library
empty-nests = Saved nests
empty-step1 = Import DXF
empty-step2 = Nest
empty-step3 = Export
empty-recent = Recent

## Result panel
rp-job = Job
rp-job-name = Job name
rp-customer = Customer
rp-job-line = { $material } · sheet { $sheet } { $unit } · spacing { $spacing } { $unit } · edge { $edge } { $unit }
rp-nesting = Nesting…
rp-improving = Improving…
rp-progress =
    { $t } s of { $limit } s · { $it ->
        [one] { $it } iteration
       *[other] { $it } iterations
    }
rp-result = Result
rp-no-result = No result yet. Press Nest.
rp-utilization = Material used (net)
rp-sheets = { $n ->
        [one] sheet
       *[other] sheets
    }
rp-cut = Cut length
rp-pierces = Pierces
rp-weight = Parts weight
rp-last-length = Last sheet length
rp-run-line = 
    { $t } s · { $it ->
        [one] { $it } iteration
       *[other] { $it } iterations
    }
rp-validation = Exact check
rp-val-waiting = Runs when nesting finishes.
rp-val-running = Checking every sheet on the original geometry…
rp-val-ok = No overlaps. Spacing and margins are respected everywhere.
rp-val-bad = { $n ->
    [one] 1 problem found
   *[other] { $n } problems found
}
rp-unplaced = Not placed
rp-seed-line = seed { $seed }
violation-outside-sheet = Part outside the sheet
violation-edge-margin = Part inside the edge margin
violation-forbidden-zone = Part in a forbidden zone
violation-zone-margin = Part too close to a forbidden zone
violation-overlap = Two parts overlap
violation-spacing = Two parts closer than the spacing
violation-guest-not-in-hole = Part not fully inside the hole
violation-bad-placement = Part placed in a way that is not allowed
rp-layouts = Sheets
rp-remnant = Clean remnant { $l } × { $w } { $unit }
reason-too-large = Larger than the sheet.
reason-rotation = Fits only at { $angle }°, which the rotation setting does not allow.
reason-no-sheets = No sheets left.
reason-search-ended = No room found before the time ran out.
fix-larger-sheet = Use the next larger sheet
fix-allow-rotation = Allow any angle for this part
fix-no-limit = Remove the sheet limit
fix-deeper = Nest longer (Deep)

## Status bar
status-ready = Ready
status-importing = Reading files…
status-exporting = Exporting…
status-best =
    best: { $sheets ->
        [one] { $sheets } sheet
       *[other] { $sheets } sheets
    }, { $util } %
status-sheets = { $n ->
    [one] 1 sheet
   *[other] { $n } sheets
}
status-valid = Checked
status-invalid = Problems
status-unchecked = Not checked yet

## Toasts
toast-imported =
    Added { $parts ->
        [one] { $parts } part
       *[other] { $parts } parts
    } ({ $pieces ->
        [one] { $pieces } piece
       *[other] { $pieces } pieces
    }).
toast-no-dxf = No DXF files found there.
toast-nothing-to-nest = There is nothing to nest. Import parts first.
toast-nest-done =
    Done: { $sheets ->
        [one] { $sheets } sheet
       *[other] { $sheets } sheets
    }, { $util } % material used.
toast-paste-none = No pasted row matched a part name. Copy two columns from Excel: part name and quantity.
toast-paste-qty =
    { $n ->
        [one] Updated 1 part
       *[other] Updated { $n } parts
    }{ $missed ->
        [0] .
       *[other] ; { $missed } rows were not matched.
    }
toast-improve-none = No better result found. The current one stays.
toast-nest-failed = Nesting could not start: { $e }
toast-invalid =
    The exact check found { $n ->
        [one] { $n } problem
       *[other] { $n } problems
    }. Export is blocked until they are fixed.
toast-exported =
    Exported { $n ->
        [one] { $n } sheet file
       *[other] { $n } sheet files
    } to { $folder }.
toast-export-failed = Export failed: { $e }
toast-settings-broken = The settings file could not be read ({ $e }). Defaults are used; the old file was kept as settings.broken.json.
toast-library = The library could not be opened: { $e }
toast-task-failed = A background task failed: { $e }
toast-settings-save = Settings could not be saved: { $e }

## Import dialog
import-title = Import DXF
import-summary =
    { $files ->
        [one] { $files } file
       *[other] { $files } files
    } · { $parts ->
        [one] { $parts } part
       *[other] { $parts } parts
    } · { $pieces ->
        [one] { $pieces } piece
       *[other] { $pieces } pieces
    }
import-file-line =
    { $parts ->
        [one] { $parts } part
       *[other] { $parts } parts
    } · { $pieces ->
        [one] { $pieces } piece
       *[other] { $pieces } pieces
    }
import-loading = Reading { $n } more files…
import-empty = Choose a file in the list.
import-only-when-needed = Only show this window when a file needs my attention
import-confirm =
    Add { $parts ->
        [one] { $parts } part
       *[other] { $parts } parts
    }
import-units = units: { $u }
import-units-assumed = units: { $u } (assumed, the file does not say)
import-layers =
    { $n ->
        [one] { $n } layer
       *[other] { $n } layers
    }
import-read-error = The file could not be read: { $e }
import-parts = Parts ({ $n })
import-all = All
import-none = None
import-no-parts = No closed outline was found in this file. Check the problems below.
import-block-part = block of several pieces
import-issues = Problems and fixes ({ $n })
import-fixed = fixed
import-layer-table = Layers
import-entities = { $n } entities
role-cut = Cut
role-mark = Mark
role-ignore = Ignore
q-border = A sheet border was found around the parts. Remove it?
q-border-ambiguous = This looks like a sheet border, but it could also be a perforated plate. Remove it?
q-border-remove = Remove border
q-border-keep = Keep as a part
q-arranged =
    This file holds { $n ->
        [one] { $n } part
       *[other] { $n } parts
    } laid out together. Split them into separate parts?
q-arranged-split = Split
q-arranged-block = Keep as one block
q-open-paths = { $n } open lines sit inside parts. Use them as marking?
q-open-paths-mark = Marking
q-open-paths-ignore = Ignore
q-qty-name = The file name says the quantity is { $n }. Use it?
q-qty-name-use = Use { $n }
q-qty-name-ignore = Ignore
q-dedupe = Identical parts were found. Group them as one part with a quantity?
q-dedupe-group = Group
q-dedupe-separate = Keep separate

## Export dialog
exp-title = Export
exp-summary = { $n ->
    [one] 1 sheet layout will be written.
   *[other] { $n } sheet layouts will be written.
}
exp-folder = Folder
exp-pattern = File names
exp-example = Example: { $name }
exp-vars = Variables: {"{"}job{"}"} {"{"}customer{"}"} {"{"}material{"}"} {"{"}thk{"}"} {"{"}n{"}"} {"{"}count{"}"} {"{"}repeat{"}"} {"{"}date{"}"}
exp-format = Format
exp-version = DXF version
exp-version-help = R2000 suits most laser software; use R12 for very old programs.
exp-contours = Contours
exp-contours-help = Closed polylines keep each contour in one piece.
exp-polylines = Closed polylines
exp-lines-arcs = Lines and arcs
exp-png = PNG picture of each sheet
exp-manifest = Parts list (CSV)
exp-text = Keep text and marking
exp-border = Sheet outline on its own layer
exp-border-help = Written on the SHEET layer, not cut.
exp-open-after = Open the folder afterwards
exp-block = Block export when the check finds problems
exp-block-help = Recommended. Turning it off shows a warning badge.
exp-block-off-warning = Export is allowed even with overlaps. Files may damage parts or the machine.
exp-invalid =
    The exact check found { $n ->
        [one] { $n } problem
       *[other] { $n } problems
    } on these sheets.
exp-override = Export anyway (I know the layout has problems)
exp-stale = The parts changed after this result. The files will contain the result as it was nested.
exp-go =
    Export { $n ->
        [one] { $n } file
       *[other] { $n } files
    }

## Settings
settings-reset-page = Reset this page
settings-reset-all = Reset all settings
tab-general = General
tab-nesting = Nesting
tab-import = Import
tab-export = Export
tab-view = View
tab-features = Features
tab-materials = Materials
tab-sheets = Sheet sizes
tab-quickbar = Quick bar
set-language = Language
set-theme = Theme
theme-dark = Dark
theme-light = Light
theme-system = System
set-ui-mode = Interface
set-ui-mode-help = Simple shows the essentials; Advanced shows every option.
set-ui-scale = UI scale
set-ui-scale-help = 0.8 to 2.0, for small or high-resolution screens.
set-tooltips = Tooltips
set-file = Settings are saved in { $path }
set-nest-defaults-help = Defaults for new jobs. The quick bar changes the open job only.
set-rotation-help = Finer steps fit better but take longer.
set-quality-help = How long the search runs.
set-smart-help = Also tries the angles that line slanted parts up with the sheet.
set-compact-help = Pushes the last sheet's parts to one end so the rest stays a clean remnant.
set-pairs-help = Pairs identical parts that interlock (L, T shapes) when there are many.
set-objective-help = What counts as better when the sheet count is equal.
set-threads = Threads
set-threads-help = 0 = all cores but one.
set-this-job = This job
set-time-limit = Time limit (s)
set-time-limit-help = 0 = from the quality setting.
set-seed = Seed
set-seed-help = Fix it to repeat a run exactly.
set-pair-min = Pair from quantity
set-pair-min-help = Only parts with at least this quantity are paired.
set-mirror-help = Mirroring is allowed in new jobs.
set-arranged = Arranged files
set-arranged-help = Files that hold many parts laid out together.
set-border = Sheet border
set-border-help = A rectangle around all parts.
set-open-paths = Open lines inside parts
set-open-paths-help = Auto = marking, Off = ignored.
set-qty-name = Quantity from file name
set-qty-name-help = For example part_x5.dxf means 5 pieces.
set-dedupe = Identical parts
set-dedupe-help = Group them as one part with a quantity.
set-auto-fix = Fix drawing problems
set-auto-fix-help = Small gaps, duplicates, overlaps.
set-join-tol = Join tolerance ({ $unit })
set-join-tol-help = Line ends closer than this are joined.
set-gap-close = Close gaps up to ({ $unit })
set-gap-close-help = Larger gaps are reported, never closed silently.
auto-auto = Auto
auto-ask = Ask
auto-off = Off
view-ids = Part numbers
view-origin = Machine origin marker
view-margins = Edge margin line
view-halo = Spacing halo
view-halo-help = A band of half the spacing around each part. Where two bands touch, the parts are at the minimum distance.
view-dead-zones = Dead zones
view-dead-zones-help = Colour the free areas that are wasted, and the useful remnant.
view-color = Colours
view-color-item = One per part
view-color-mono = Single colour
view-color-status = Cut / pending
view-quality = Drawing quality
view-quality-help = Low leaves out detail for slow computers. Automatic does so only for very large layouts.
view-quality-high = High
view-quality-low = Low
view-gpu = Graphics card
view-gpu-help = Off draws with the processor. Takes effect the next time Nester starts.
feat-help = Switch off what you do not use. A switched-off feature disappears completely; its data is kept.
feat-mirror = Mirroring
feat-mirror-help = Allow flipping parts.
feat-grain = Grain direction
feat-grain-help = Lock some parts to 0° or 0°/180°.
feat-marking = Marking and text
feat-marking-help = Engraving lines and text from the MARK layer.
feat-png = PNG pictures
feat-png-help = A picture of each sheet for the operator.
feat-manifest = Parts list (CSV)
feat-manifest-help = Which parts are on which sheet.
feat-live-stats = Live statistics
feat-live-stats-help = Sheets, utilization and check status in the status bar.
feat-revisions = Drawing history
feat-revisions-help = Older drawings of library parts, and a notice when a saved nest uses an old one.
mat-help = Spacing left empty follows the thickness: max(2 mm, thickness).
mat-name = Name
mat-thk = Thickness
mat-density = kg/m³
mat-spacing = Spacing
mat-edge = Edge
mat-add = Add material
sheets-help = Length runs along X (the direction sheets fill), width along Y.
sheets-length = Length ({ $unit })
sheets-width = Width ({ $unit })
sheets-default = Default
sheets-is-default = Default
sheets-make-default = Make default
sheets-add = Add size
quick-help = Choose what the quick bar shows in Simple mode. Advanced mode shows everything.
qb-spacing-help = Spacing

## Shortcuts
sc-title = Keyboard shortcuts
sc-save = Save the job
sc-quick-add = Add a part from the library
sc-rename = Rename (library)
sc-zoom-in = Zoom in
sc-zoom-out = Zoom out
sc-sheet-prev = Previous sheet
sc-sheet-next = Next sheet
sc-rotate-back = Rotate back
sc-mirror = Mirror
sc-lock = Lock / unlock
sc-swap = Swap two parts
sc-change = Change shortcuts
sc-help-settings = Click a key to change it, then press the new one. Esc cancels, Backspace removes it.
sc-press = Press a key…
sc-reset-all = Reset all shortcuts
sc-moved = { $keys } no longer does “{ $action }”.
tab-shortcuts = Shortcuts
sc-import = Import files
sc-import-folder = Import a folder
sc-nest = Nest
sc-stop = Stop, close a dialog, clear the selection
sc-export = Export
sc-undo = Undo
sc-redo = Redo
sc-paste-qty = Paste quantities from Excel
sc-fit = Fit everything
sc-delete = Remove the selected part
sc-settings = Settings
import-remove-file = Remove this file from the import
item-name = Name
sc-mode = Switch Simple / Advanced
sc-help = This list
sc-mouse-keys = Mouse
sc-mouse = Wheel zooms at the cursor, middle drag (or Space + drag) pans, click selects, drag moves a part or draws a selection box.

## Manual editing
edit-no-selection = Select a part first
edit-locked = The part is locked
edit-not-allowed = This rotation is not allowed for the part (hold Alt to override)
edit-no-room = There is no free place for it
edit-other-material = A part cannot move to a sheet of another material
edit-swap-two = Select exactly two parts to swap
edit-failed = The edit failed
ed-title = Edit sheets
ed-hint = Click a part, or drag a box over several. Drag to move.
ed-pose = x {$x}  ·  y {$y}  ·  {$a}°
ed-gap = Gap between them: {$d} mm
ed-rotate-ccw = Rotate
ed-rotate-cw = Rotate back
ed-rotate-by = Rotate by °
ed-lock = Lock
ed-remove = Remove
ed-mirror = Mirror
ed-swap = Swap
ed-renest-selection = Re-nest selection
ed-sheet = Sheet {$n}
ed-compact = Compact
ed-renest-sheet = Re-nest sheet
ed-lock-sheet = Lock sheet
ed-unlock-sheet = Unlock sheet
ed-add-sheet = Add sheet
ed-renest = Re-nest unlocked
ed-measure = Measure
ed-move-to = Move to sheet
ed-place = Place
ed-options = Editing options
ed-history = History
ed-compact-ask = Compact the sheet?
ed-yes = Yes
ed-no = No
ed-never = Don't ask again
ed-auto-off = Off
ed-auto-ask = Ask
ed-auto-auto = Automatic
sc-nudge = Move the selected parts (Shift ×10, Ctrl ÷10)
sc-push = Push until it touches
sc-rotate = Rotate
sc-compact = Compact the sheet
sc-renest = Re-nest unlocked parts
sc-select-all = Select all on the sheet
sc-measure = Measure
sc-zoom-selection = Zoom to the selection
sc-alt = Held while dragging: no snap, no collision check


## Settings search, presets, first-run wizard, machine
search-settings = Search settings…
search-none = No setting matches.
search-advanced = Advanced
preset-help = A preset is a named set of run and export settings. Using one changes the open job only.
preset-builtin = built in
preset-use = Use
preset-active = In use
preset-export = Export to a file
preset-import = Import…
preset-name = Preset name
preset-save = Save current as preset
tab-presets = Presets
tab-machine = Machine
wiz-title = Welcome to Nester
wiz-intro = Four quick choices. You can change them later in Settings.
wiz-machine = Machine
wiz-machine-help = Wood routers come in a later version.
wiz-sheet = Usual sheet size ({ $unit })
wiz-material = Usual material
wiz-skip = Skip
wiz-finish = Start
machine-laser = Laser
machine-help = How the DXF files are written for your machine.
machine-origin = Zero point
machine-origin-help = The sheet corner that becomes (0, 0).
machine-rotate = Turn the output
machine-rotate-help = Rotates the whole sheet in the exported file.
machine-layer-cut = Cut layer
machine-layer-mark = Marking layer
machine-layer-sheet = Sheet outline layer
machine-layer-invalid = Not a valid DXF layer name; the previous name is kept.
machine-blocks = Parts as blocks
machine-blocks-help = One block per part, inserted at each position.
machine-reset = Restore laser defaults
corner-bottom-left = Bottom left
corner-bottom-right = Bottom right
corner-top-left = Top left
corner-top-right = Top right
set-wizard = Run the setup wizard again
set-prompts = Reset all prompts
set-export-all = Export all settings…
set-import-all = Import settings…
qb-preset = Preset
preset-name-fast = Fast
preset-name-normal = Normal
preset-name-max-quality = Max quality
preset-name-overnight = Overnight
preset-pick = Custom
toast-preset-saved = Preset saved.
toast-preset-imported = Preset "{ $name }" added.
toast-settings-exported = Settings exported.
toast-settings-imported = Settings imported.
toast-prompts-reset = Questions you silenced will be asked again.
toast-file-failed = The file could not be used: { $e }
search-open = Open

## Paste from a spreadsheet
paste-title = Paste from a spreadsheet
paste-help = Say what each column holds. Rows are matched to parts by name.
paste-header = The first row is a header
paste-remember = Don't ask again for pastes with the same columns
paste-matches = Rows matched: { $n }. Not matched: { $missed }.
paste-apply = Apply
col-ignore = Not used
col-name = Part name
col-qty = Quantity
col-priority = Priority
col-material = Material

## Batch edit
batch-selected = { $n ->
    [one] 1 part selected
   *[other] { $n } parts selected
}
batch-apply = Apply to the selected parts
batch-all = All
batch-clear = Clear
batch-help = Ctrl+click adds a part, Shift+click selects a range.
## About
tip-about = About
about-title = About
about-version = Version
about-copyright = © 2026 Abdallah. All rights reserved.
about-third-party = Third-party software
about-third-party-text = 
    Built with open-source components, including jagua-rs (MPL-2.0, unmodified), Iced, and the Inter, Noto Sans Arabic and Lucide fonts.
    github.com/JeroenGar/jagua-rs
about-open-licenses = Open the licence texts
about-no-licenses = The licence texts are included with the installed and portable versions.
search-title = Search results

## Units, provenance and the remaining settings
unit-mm = mm
unit-in = in
unit-now = { $unit }
unit-m = m
unit-ft = ft
unit-kg = kg
unit-choice-mm = Millimetres
unit-choice-inch = Inches
set-units = Units
set-units-help = How lengths are shown and typed. Files stay in millimetres, and material names keep their thickness in mm.
set-decimals = Decimals
setting-changed = changed
tip-reset-default = Back to the default
set-start-corner = Start corner
set-start-corner-help = The sheet corner where placing begins.
set-fill-direction = Fill direction
set-fill-direction-help = The way a sheet fills up.
fill-x = Along the length
fill-y = Along the width
set-priority-first = Priority parts first
set-priority-first-help = Off = part priorities are ignored.
set-performance = Performance
set-keep-core = Keep one core free
set-keep-core-help = Keeps the interface smooth while nesting (when threads = 0).
set-cache = Shape cache (MB)
set-cache-help = More memory can speed up large jobs.
set-default-units = Files without units
set-default-units-help = The unit assumed when a DXF file does not say.
set-text-mark = Import text as marking
set-text-mark-help = Off = text is ignored.
set-hidden-layers = Read hidden and frozen layers
set-auto-orient = Straighten split parts
set-auto-orient-help = Turns parts taken from an arranged file upright.
set-curve-tol = Curve tolerance ({ $unit })
set-curve-tol-help = How close arcs follow splines and ellipses.
set-match-tol = Identical-part tolerance ({ $unit })
set-match-tol-help = Shapes that differ less than this count as one part.
set-qty-pattern = Quantity pattern
set-qty-pattern-help = A regular expression on the file name; the first group is the quantity.
set-qty-pattern-invalid = Not a usable pattern; the previous one is kept.
set-layer-rules = Layer rules
set-layer-rules-help = The first matching name decides; other layers are cut. * stands for any text.
set-layer-rules-add = Add rule
exp-overwrite = When a file exists
overwrite-ask = Ask
overwrite-replace = Replace
overwrite-keep = Keep both
overwrite-question = { $n ->
    [one] 1 file with this name already exists.
   *[other] { $n } files with these names already exist.
}
dont-ask-again = Don't ask again
set-tolerance = Check tolerance (µm)
set-tolerance-help = How much short of the spacing the final check accepts. 1 is recommended.
set-thumbnails = Part pictures in the list
mat-duplicate = Two materials have the same name and thickness; only the first is used.

## Autosave and recovery

set-reopen-last = Reopen last job on start
set-autosave = Autosave
set-autosave-help = Keeps a recovery copy of work that is not saved in the library yet.
set-autosave-every = { $n } s
set-restore-work = Unsaved work after a crash
set-restore-work-help = Restore it (Auto), ask first, or start without it (Off).
set-layout = One file for all sheets
set-layout-help = Writes every sheet layout once, side by side, in one DXF. The manifest says how many times to cut each.
restore-title = Unsaved work found
restore-question = "{ $name }" has changes that were not saved. Restore them?
restore-yes = Restore
restore-no = Discard
toast-autosave-failed = Autosave failed: { $e }
toast-recovery-damaged = The recovery file could not be read: { $e }

## Import problems (IMP codes, PLAN §7.2)
issue-IMP001 = No units in file; using { $units }
issue-IMP002 = Suspicious part size ({ $size }); probably wrong units, suggested scale { $scale }
issue-IMP003 = Open contour: gap of { $gap } mm
issue-IMP004 = { $count ->
        [one] 1 duplicate or overlapping entity removed
       *[other] { $count } duplicate or overlapping entities removed
    }
issue-IMP005 = { $count ->
        [one] 1 zero-length entity removed
       *[other] { $count } zero-length entities removed
    }
issue-IMP006 = Self-intersecting contour
issue-IMP007 = Parts touch through shared edges
issue-IMP008 = Unsupported entities ignored: { $types }
issue-IMP009 = Block recursion or nesting too deep: { $block }
issue-IMP010 = Sheet border detected
issue-IMP011 = { $count ->
        [one] 1 marking item outside any part ignored
       *[other] { $count } marking items outside any part ignored
    }
issue-IMP012 = Tiny part ({ $size }): probably drawing debris
issue-IMP013 = { $count ->
        [one] 1 non-planar entity skipped (extrusion not ±Z)
       *[other] { $count } non-planar entities skipped (extrusion not ±Z)
    }
issue-IMP014 = { $count ->
        [one] 1 arc under non-uniform scale converted to arcs within tolerance
       *[other] { $count } arcs under non-uniform scale converted to arcs within tolerance
    }
issue-IMP015 = Text decoded with fallback code page { $codepage }
issue-IMP016 = { $count ->
        [one] 1 tiny closed contour inside a part: a hole or exploded text?
       *[other] { $count } tiny closed contours inside a part: holes or exploded text?
    }
issue-IMP017 = No usable geometry in file
issue-IMP018 = File cannot be parsed: { $reason }
issue-IMP019 = Contour too small to cut ({ $size })
issue-IMP020 = { $count ->
        [one] 1 identical part at the same location
       *[other] { $count } identical parts at the same location
    }
issue-at-line = (line { $line })
issue-at-byte = (byte { $byte })
issue-at-point = at { $point }
issue-at-box = in { $box }

## Menu bar
menu-file = File
menu-edit = Edit
menu-view = View
menu-nest = Nest
menu-library = Library
menu-help = Help
menu-export = Export…
menu-settings = Settings…
menu-exit = Exit
menu-parts-panel = Parts list at the side
menu-result-panel = Result panel
menu-parts-table = Parts table
menu-advanced = Advanced mode
menu-dark = Dark theme
menu-nest-settings = Nesting settings…
menu-machine = Machine settings…

## Parts table
tip-table = Show the parts as a table
tip-panel-table = Show or hide the parts table
tip-table-side = Back to the side list
tip-columns = Choose the columns
table-columns = Columns
table-no-match = Nothing matches the search.
table-open-part = Open the part
table-override = Settings for this part
table-left-out = Left out of nesting
table-not-nested = Not nested yet
table-all-placed = All pieces placed
table-some-left = Some pieces are not placed
tcol-status = Status
tcol-picture = Picture
tcol-code = Code
tcol-placed = Placed
tcol-left = Left
tcol-notes = Notes
