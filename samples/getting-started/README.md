# Sample parts

A small made-up job for trying Nester. The walk-through is in the [user guide](../../docs/USER_GUIDE.md)
([بالعربي](../../docs/USER_GUIDE.ar.md)).

| File | What it shows |
|---|---|
| `base-plate_x6.dxf`, `flange_x8.dxf`, `bracket-L_x24.dxf`, `gusset_x24.dxf` | Parts whose file name carries the quantity |
| `washer.dxf` | A small part to try gap filling with |
| `old-arranged-sheet.dxf` | An old sheet drawing with parts already laid out: border and split questions |
| `quantities.tsv` | New quantities to copy and paste with Ctrl+Shift+V |

Regenerate with `pip install ezdxf==1.4.5 && python3 tools/gen_getting_started.py samples/getting-started`.
