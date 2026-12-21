# ESICUP benchmark instances

These JSON files are academic nesting benchmark instances (ESICUP: albano, dagli, fu, jakobs1, mao, marques,
shapes0, shirts, swim, trousers), converted to JSON by the jagua-rs project:
<https://github.com/JeroenGar/jagua-rs/tree/main/assets> (copied unmodified on 2026-12-19).

The JSON conversions are distributed by jagua-rs under the Mozilla Public License 2.0
(<https://mozilla.org/MPL/2.0/>). They are used here only as benchmark input (PLAN §14.3) and are not part of
the shipped product.

Format: `strip_height`, and `items[]` with `demand`, allowed rotations (`orientation.rotation.angles`, degrees)
and `shape.data` (simple polygon vertices).
