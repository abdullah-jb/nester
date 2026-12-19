# T0.6 UI spike — Iced 0.14 prototype

Prototype in `crates/nest-app` (replaced in Phase 4). Built by CI for Windows as `nest-app.exe`
(artifact `nest-windows-x64`).

## What it shows
- Panels: toolbar, library (left), canvas (centre), properties (right), editable table (bottom), status bar.
- Canvas with **50,000 polygons on 25 sheets**:
  - GPU path: custom `shader` widget, one vertex buffer per part type and one instance buffer, one instanced draw call per part type.
  - CPU path (button "Renderer", or `NEST_GPU=off`): `canvas` widget with viewport culling and level of detail (parts < 3 px drawn as boxes). With `ICED_BACKEND=tiny-skia` the whole UI uses Iced's software renderer.
  - Drag = pan, wheel = zoom about the cursor, "Fit". "Benchmark 5 s" animates zoom/pan and reports average fps and the worst frame time.
- Arabic text with shaping (bundled Noto Sans Arabic, `Shaping::Advanced`); the "العربية / English" button switches every label. Layout stays left-to-right (D4).
- Virtual table: 1,000 rows, only visible rows are built; name and quantity are editable.

## Measured in the cloud container (no GPU; Vulkan through Mesa lavapipe software rasterizer; Xvfb 1400×900)

| Mode | 50,000 parts, Benchmark 5 s |
|---|---|
| GPU path on lavapipe (software Vulkan) | 29 fps, worst frame 67 ms |
| CPU canvas path on the wgpu renderer | 51 fps, worst frame 45 ms |
| CPU canvas path on tiny-skia (`ICED_BACKEND=tiny-skia`) | 48 fps, worst frame 75 ms |

These numbers say nothing about a real GPU: lavapipe runs the GPU path on the CPU. The owner's Windows PC is the real test.

## Screenshots (cloud, Xvfb)
- `gpu_fit_50k.png`: all 25 sheets, 50,000 parts.
- `gpu_zoomed.png`: zoomed in, GPU path.
- `tiny_skia_cpu_fallback.png`: software renderer + CPU canvas.
- `arabic_ui_table_scrolled.png`: Arabic UI, table scrolled to row 27.
- `arabic_label.png`: shaped Arabic text.

## Owner check (Windows) — see docs/STATUS.md for the step-by-step list
