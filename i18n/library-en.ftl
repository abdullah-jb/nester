# Library screen (PLAN §11.10)
lib-title = Library
lib-tab-parts = Parts
lib-tab-nests = Nests
lib-tip-open = Library. Add a part quickly
lib-tip-save = Save the job and its nest
lib-close = Close
lib-search = Search name, code, tags, notes
lib-search-nests = Search name, customer, material, date, part
lib-add-files = Add files
lib-add-folder = Add folder
lib-data = Data:
lib-backup = Back up now
lib-restore = Restore…
lib-package-export = Export package
lib-package-import = Import package
lib-settings-export = Export settings
lib-settings-import = Import settings
lib-view-all = All parts
lib-view-recent = Recently added
lib-view-most-used = Most used
lib-view-archived = Archived
lib-view-filler = Filler
lib-categories = Categories
lib-category = Category
lib-uncategorized = Uncategorized
lib-new-category = New category
lib-merge-into = Merge into…
lib-move-up = Move up
lib-move-down = Move down
lib-tags = Tags
lib-tags-hint = tags, separated by commas
lib-remove-tag = Remove tag
lib-rename = Rename
lib-delete = Delete
lib-sort-recent = Newest
lib-sort-name = Name
lib-sort-code = Code
lib-sort-size = Size
lib-sort-most-used = Most used
lib-grid = Grid
lib-list = Table
lib-used-any = Used or not
lib-used-yes = Used in a job
lib-used-no = Never used
lib-size = Size (mm)
lib-min = min
lib-max = max
lib-count =
    { $n ->
        [one] 1 part
       *[other] { $n } parts
    }
lib-empty = No parts here. Add files, or drop DXF files and folders on this window.
lib-more = Show { $n } more
lib-jobs =
    { $n ->
        [one] 1 job
       *[other] { $n } jobs
    }
lib-selected = { $n } selected
lib-add-to-job = Add to job
lib-add-tags = Add tags
lib-rename-many = Rename many
lib-duplicate = Duplicate
lib-export-dxf = Export DXF
lib-archive = Archive
lib-restore-part = Restore
lib-delete-forever = Delete forever
lib-revision = Revision { $n }
lib-code = Code
lib-notes = Notes
lib-save = Save
lib-replace = Replace drawing
lib-used-in = 
    Used in { $jobs ->
        [one] 1 job
       *[other] { $jobs } jobs
    } and { $nests ->
        [one] 1 nest
       *[other] { $nests } nests
    }
lib-in-job = In this job
lib-drop-here = Drag parts here, or double-click them.
lib-default-qty = Quantity when adding
lib-double-click = Double-click does
lib-status-any = Any status
lib-status-draft = Draft
lib-status-sent = Sent to the machine
lib-status-partially-cut = Partly cut
lib-status-cut = Cut
lib-no-nests = No saved nests yet. Nest a job, then press Ctrl+S.
lib-nest-facts =
    { $sheets ->
        [one] 1 sheet · { $util }%
       *[other] { $sheets } sheets · { $util }%
    }
lib-open = Open
lib-repeat = Repeat ×
lib-open-now = Open now: { $name }
lib-mark-cut = Tick the sheets that are already cut.
lib-sheet = Sheet { $n } (×{ $repeat }, { $parts } parts)
lib-remaining = Nest what is left
lib-save-new = Save as new nest
lib-ok = OK
lib-name = Name
lib-mode-replace = Find and replace
lib-mode-affix = Prefix and suffix
lib-mode-pattern = Pattern
lib-find = Find
lib-replace-with = Replace with
lib-prefix = Prefix
lib-suffix = Suffix
lib-pattern-hint = Pattern: {"{"}name{"}"} {"{"}code{"}"} {"{"}category{"}"} {"{"}w{"}"} {"{"}h{"}"} {"{"}n{"}"}
lib-empty-name = A name cannot be empty.
lib-confirm-delete-category = Delete this category? { $parts } parts and { $subs } subcategories move one level up. No part is deleted.
lib-confirm-delete-parts = Delete { $n } parts forever? Parts used by a job or a nest are kept.
lib-confirm-restore = Replace the library with { $file }? The current library is kept as a backup.
lib-quick-title = Quick add to the job
lib-quick-hint = name or code, e.g. bracket x20
lib-quick-help = ↑↓ choose · Enter adds · Esc closes
lib-link-existing = Already in the library as “{ $name }” — use it
lib-folder-categories = One category per subfolder
lib-copy-name = { $name } (copy)
lib-unavailable = The library is not available.
lib-error = Library: { $e }
lib-added-to-job =
    { $n ->
        [one] Added 1 piece to the job
       *[other] Added { $n } pieces to the job
    }
lib-saved = Saved (version { $v })
lib-saved-parts =
    { $n ->
        [one] Added 1 part to the library
       *[other] Added { $n } parts to the library
    }
lib-already-there =
    { $n ->
        [one] 1 part was already in the library
       *[other] { $n } parts were already in the library
    }
lib-nothing-to-save = Nest the job first, then save.
lib-nest-first = The job changed. Nest it again, then save.
lib-newer-revision = 
    { $n ->
        [one] 1 part has a newer drawing
       *[other] { $n } parts have a newer drawing
    } in the library; this nest keeps the old one.
lib-nothing-left = Every sheet is cut. Nothing is left.
lib-code-taken = 
    Saved. { $n ->
        [one] 1 other part has
       *[other] { $n } other parts have
    } the same code.
lib-renamed = 
    Renamed { $n ->
        [one] 1 part
       *[other] { $n } parts
    }
lib-new-revision = Saved as revision { $n }
lib-replace-one = The file must contain exactly one part (it has { $n }).
lib-exported-parts = 
    Exported { $n ->
        [one] 1 part
       *[other] { $n } parts
    }
lib-backup-done = Backup written
lib-restored = Library restored
lib-package-written = Package written ({ $n } items)
lib-package-read = Package imported ({ $n } new items)
lib-settings-written = Settings exported
lib-settings-read = Settings imported
lib-deleted = 
    Deleted { $n ->
        [one] 1 part
       *[other] { $n } parts
    }
lib-kept-used = 
    Kept { $n ->
        [one] 1 part that a job or nest uses
       *[other] { $n } parts that jobs or nests use
    }
lib-history = Drawing history
lib-history-line = Revision { $n } · { $date } · { $size }
lib-use-this = Use this one
lib-defaults = In every job
lib-may-mirror = May be mirrored
lib-send = Mark as sent
lib-unsend = Back to draft
lib-versions = Saved versions
lib-version-line = Version { $n } · { $date } · sheets: { $sheets }
lib-old-version = This is an older version. Saving makes it the newest one.
lib-update = Use the newest drawings and check again
lib-place = Put on the sheet
lib-place-hint = Click a sheet to place the part. Esc stops.
lib-add-nest-parts = Add its parts to the current job
lib-added-to-job =
    { $n ->
        [one] Added 1 piece to the job
       *[other] Added { $n } pieces to the job
    }
lib-use-nest = Nest: { $name }
lib-use-job = Job: { $name }
lib-move-to = Move to category…
