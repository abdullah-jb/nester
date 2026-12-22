# Nester — user guide

Nester lays DXF parts out on steel sheets with as little waste as possible and writes clean DXF files for the laser.
It works offline; your files stay on your computer.

[دليل الاستخدام بالعربي](USER_GUIDE.ar.md)

## 1. Install

Run `Nester-Setup-….exe` and follow the steps. The setup file is not signed yet, so Windows may show
**Windows protected your PC**: press **More info**, then **Run anyway**.

Your settings and library are kept in `%APPDATA%\Nest`. Updating the program does not touch them, and removing it
keeps them unless you choose to delete them.

On the first start a short wizard asks for your language, usual sheet size and material, and Simple or Advanced.
**Skip** keeps the defaults; **Settings → General** runs it again.

## 2. Try it with the sample parts

The folder [`samples/getting-started`](../samples/getting-started) holds a small made-up job.

1. Drag its five part files (everything except `old-arranged-sheet.dxf`) onto the Nester window.
2. Press **Add 5 parts**.
3. In the **Sheet** box at the top choose **2000 × 1000**, and in **Quality** choose **Fast (5 s)**.
4. Press **Nest** (F5) and watch the sheet fill.
5. Press **Export** (Ctrl+E), then **Export 1 file**.

That is the whole job: **Import → Nest → Export**.

## 3. The window

![The main window after nesting](guide/en/01-window.png)

| | Area | What it is for |
|---|---|---|
| 1 | Toolbar | Import, library, save, Nest / Stop, Improve, Export, undo and redo; on the right: Simple / Advanced, language, theme, shortcuts, about, settings |
| 2 | Quick bar | Preset, material, sheet, rotation and quality for this job |
| 3 | Parts | The job's parts and how many of each you need |
| 4 | Sheet view | The sheets. Drag with the middle button to move, use the wheel to zoom, **F** to see everything |
| 5 | Job and result | Editing tools, job name and customer, result figures and the exact check |

## 4. Import

![The import window](guide/en/02-import.png)

Use **Import** (Ctrl+O), the folder button (Ctrl+Shift+O), or drag files and folders onto the window.

The import window lists each file with its parts, quantities, units and anything it found wrong or fixed. Untick a
part to leave it out, or change its name and quantity there. Press **Add … parts** to finish.

Nester may ask about a file:

| Question | Meaning |
|---|---|
| Sheet border found | Remove the rectangle around the parts, or keep it as a part |
| Arranged file | Many parts drawn together: **split** them into separate parts, or keep **one block** |
| Open lines inside parts | Use them as **marking**, or ignore them |
| Quantity in the file name | `flange_x8.dxf` means 8 pieces |
| Identical parts | Count them as one part with a quantity |

Try `old-arranged-sheet.dxf` to see the first two. Each question has **Don't ask again**; change your answer later
under **Settings → Import**. A file is read in its own units; if it has none, the default unit is assumed and shown.

## 5. Parts and quantities

- Change a quantity with **−** and **+**, or type it.
- Click a part to give it its own rotation or material, to leave it out, duplicate it or remove it. **Advanced**
  mode adds a priority.
- **Paste from Excel:** copy two columns (part name, quantity) and press **Ctrl+Shift+V**. Check what each column
  holds, then press **Apply**. Try it with `samples/getting-started/quantities.tsv`.

![Pasting quantities from a spreadsheet](guide/en/03-paste.png)

## 6. Before you nest

| Box | What it sets |
|---|---|
| **Preset** | Fast, Normal, Max quality, Overnight, or one you saved |
| **Material** | Material and thickness. It sets the spacing between parts (2 mm, or the thickness if larger) and the edge margin |
| **Sheet** | The sheet size |
| **Rotation** | None, every 90°, 10°, 5°, 1°, or your own step. Finer steps fit tighter and take longer |
| **Quality** | Fast (5 s), Normal (30 s), Deep (3 min), or until you stop |

**Advanced** mode adds the number of sheets you have, spacing and margin, what to optimise for, and options such as
pairing parts and compacting the last sheet.

## 7. Nest and read the result

Press **Nest** (F5). The result keeps improving on screen; **Stop** (Esc) keeps the best one found. **Improve**
searches again from the current result.

The panel on the right shows the share of material used, the number of sheets, cut length, pierces, weight, the
length used on the last sheet and the clean remnant. Parts that did not fit are listed with the reason and a button
that fixes it.

**Exact check:** after every run each sheet is checked on your original drawings for overlaps, spacing and margins.
If it finds a problem, export is blocked.

## 8. Adjust by hand

![Editing a part on the sheet](guide/en/04-edit.png)

Click a part, or drag a box over several, then drag to move. The tools are in the right panel.

| Keys | Action |
|---|---|
| Arrows (Shift ×10, Ctrl ÷10) | Move a little |
| Alt + arrow | Push until it touches |
| R / Shift+R | Rotate |
| M | Mirror (when mirroring is on) |
| L | Lock the part in place |
| S | Swap two selected parts |
| Del | Take the part off the sheet |
| C | Compact the sheet |
| D | Measure |
| Z | Zoom to the selection |
| Ctrl+A | Select everything on the sheet |
| Ctrl+Shift+N | Nest again everything that is not locked |

Hold **Alt** while dragging to move freely without snapping or collision checks. Every change can be undone.

## 9. Fill the gaps with small parts

Small consumable parts (washers, spacers) can be packed into the space left between the job's parts.

1. Turn on **Settings → Features → Gap filling**.
2. Open the library, select the small part and press **Use as filler**. You can limit how many per sheet or job.
3. Nest the job, then press **Fill gaps**. Check the preview and press **Apply**.

![Preview of gap filling](guide/en/05-filler.png)

**Gaps only** keeps the clean remnant; **All free space** fills everything. **Remove filler** takes the pieces out
again. The job's own parts never move.

## 10. Export

![The export window](guide/en/06-export.png)

- Press **Export** (Ctrl+E). Choose the folder and the file-name pattern. Variables: `{job}` `{customer}`
  `{material}` `{thk}` `{n}` `{count}` `{repeat}` `{date}`.
- A name ending in `_x2` means: cut this sheet twice.
- **R2000** suits most laser software; use **R12** for very old programs.
- **Closed polylines** keep each contour in one piece; **Lines and arcs** writes them separately.
- You can also get a PNG picture of each sheet and a CSV parts list.
- **Settings → Export** can write all sheets into one file and decides what happens when a file already exists.
- **Settings → Machine** sets layer names, the zero point and output rotation.

## 11. Library

Open it with the box button in the toolbar. Imported parts are kept there.

![The parts library](guide/en/07-library.png)

- **Find:** search by name, code, tags or notes; use categories, sorting, size and the built-in views.
- **Use:** double-click a part to add it to the job, or select several and press **Add to job**.
- **Quick add:** press **Ctrl+L**, type for example `bracket x20`, press Enter.
- **Organise:** add files or folders without touching the open job, rename (F2), rename many at once, tag, move to
  a category, archive. Deleting a category never deletes parts.

**Saved nests:** press **Ctrl+S** (or the disk button) after nesting. On the **Nests** tab you can open a nest, repeat
it ×N, mark it as sent, tick the sheets already cut and **Nest what is left**.

![Saved nests](guide/en/08-nests.png)

**Move to another PC:** use **Back up now** and **Restore**, or **Export package** / **Import package** for selected
parts and nests. Nester also makes a backup once a day.

## 12. Settings

![The features page](guide/en/09-features.png)

- **Simple** mode shows the essentials; **Advanced** shows every option. Ctrl+, opens Settings.
- **Features:** switch off what you do not use. It disappears completely and its data is kept.
- **General:** language (English / العربية), light or dark theme, millimetres or inches, interface size, autosave.
- **Search** the settings in the box above the list. A setting you changed is marked, with a button to reset it.

## 13. Keyboard shortcuts

| Keys | Action |
|---|---|
| Ctrl+O / Ctrl+Shift+O | Import files / a folder |
| F5 | Nest |
| Esc | Stop, close a window, clear the selection |
| Ctrl+E | Export |
| Ctrl+S | Save to the library |
| Ctrl+L | Quick add from the library |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+Shift+V | Paste quantities |
| F, +, − | Fit everything, zoom in, zoom out |
| Page Up / Page Down | Previous / next sheet |
| Ctrl+M | Simple / Advanced |
| Ctrl+, | Settings |
| ? | List of shortcuts |

## 14. If something goes wrong

- **The program closed suddenly:** on the next start it offers to **Restore** your unsaved work.
- **The window is black or the sheets do not draw:** set **Settings → View → Graphics card** to **Off** and start
  Nester again. If you cannot reach Settings, open a command prompt in the program's folder, type
  `set ICED_BACKEND=tiny-skia`, then start the program from the same window.
- **A part is missing or looks wrong after import:** read the problem list in the import window; it points at the
  lines it could not use.
