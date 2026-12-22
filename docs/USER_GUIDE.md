# Nest — user guide (draft)

Nest lays DXF parts out on steel sheets with as little waste as possible and writes clean DXF files for the laser.
This is a short first draft; screenshots come with task T7.3.

## 1. The three steps
1. **Import** your DXF files (toolbar **Import**, Ctrl+O, or drag files or a folder onto the window).
2. **Nest** (F5). Parts appear on the sheets live and the result keeps improving. **Stop** (Esc) keeps the best result found so far.
3. **Export** (Ctrl+E). One DXF file per sheet, plus optional PNG pictures and a CSV parts list.

## 2. Import
- The import window lists each file with its parts, quantities, units, and any problems it found and fixed.
- Questions it may ask:
  - **Sheet border found** — remove it, or keep it as a part (a perforated plate is always asked about).
  - **Arranged file** (many parts laid out together) — split into separate parts, or keep as one block.
  - **Open lines inside parts** — use them as marking, or ignore them.
  - **Quantity from the file name** — `part_x5.dxf` means 5 pieces.
  - **Identical parts** — group them as one part with a quantity.
- Every question has "Don't ask again". Change the answer later in **Settings → Import**.
- Files are always read in their own units. If a file does not say, the default unit is assumed and shown.

## 3. Before nesting: the quick bar
- **Material** and thickness: sets the spacing (at least 2 mm, or the thickness if larger) and the edge margin.
- **Sheet** size and how many sheets are available.
- **Rotation**: none, every 90°, 10°, 5°, 1°, or a custom step. Finer steps fit tighter but take longer.
- **Quality**: Fast (5 s), Normal (30 s), Deep (3 min).
- In the parts list you can give one part its own rotation, material, priority or grain lock, or leave it out.

## 4. Reading the result
The right panel shows: sheets used, material used (net), cut length, pierces, parts weight, last sheet length,
the clean remnant, and parts that were **not placed** with the reason and a one-click fix
(larger sheet, allow any angle, remove the sheet limit, nest longer).

**Exact check:** after every nest, each sheet is checked on the original geometry for overlaps, spacing and margins.
Export is blocked if it finds a problem (you can turn this off in Settings; a permanent warning is then shown).
- **Spacing halo** (Settings → View) shows half the spacing around each part; two halos that touch mean the minimum distance.

## 5. Export
- Folder and file-name pattern (variables `{job}` `{customer}` `{material}` `{thk}` `{n}` `{count}` `{repeat}` `{date}`).
- DXF version: R2000 suits most laser software; R12 for very old programs.
- Contours: closed polylines (each contour in one piece) or separate lines and arcs.
- A file name ending in `_x2` means: cut this sheet twice.
- **One file for all sheets** (Settings → Export) writes every layout once, side by side; the manifest says how many times to cut each.

## 6. Settings and features
- **Simple** mode shows the essentials; **Advanced** shows every option (Ctrl+, opens Settings).
- **Features** page: switch off what you do not use. A switched-off feature disappears completely; its data is kept.
- Language (English / العربية) and light or dark theme are in the toolbar.

- **First start:** a short wizard (language, sheet size, material, Simple/Advanced). "Skip" keeps the defaults; run it again from Settings → General.
- **Search:** type in the box above the settings pages (English or Arabic).
- **Presets:** pick Fast / Normal / Max quality / Overnight on the quick bar, or save the current job's settings under a name on the Presets page and export it as a `.nestpreset` file.
- **Machine:** DXF version, layer names, zero point and output rotation.

## 7. Keyboard shortcuts
| Key | Action |
|---|---|
| Ctrl+O / Ctrl+Shift+O | Import files / a folder |
| F5 | Nest |
| Esc | Stop, close a dialog, clear the selection |
| Ctrl+E | Export |
| Ctrl+Z / Ctrl+Y | Undo / Redo |
| F, +, − | Fit everything, zoom in, zoom out |
| Del | Remove the selected part |
| Ctrl+, | Settings |
| ? | Shortcut list |

Mouse: drag to pan, wheel to zoom at the cursor, click a part to select it.

## 8. If something goes wrong
- Your work is saved automatically; after a crash Nest offers **Restore / Discard** on the next start.
- **Create problem report** makes a zip with logs and settings (DXF files only if you tick them) to send to support.
- Black window or no canvas on Windows: close Nest and start it from a command prompt after `set ICED_BACKEND=tiny-skia` (software drawing), then tell us what happened.
