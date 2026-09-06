# Native widget raster fixtures

These curated, non-private examples render the production document, dependency
graph, and ledger widgets through `egui_kittest` and an explicitly selected Apple
Metal adapter at 1280 × 800 pixels, in light and dark themes. They are widget
surface baselines, not screenshots of the full application or proof of a native
window lifecycle. Portable accessibility/interaction tests remain separate.

Run the ignored `widgets::visual_tests::native_metal_light_and_dark_widget_baselines`
test explicitly through the repository process wrapper. A machine without Metal
does not silently substitute a semantic-only or blank-image pass.

Without `UPDATE_SNAPSHOTS`, missing or changed images fail and produce `.new.png`
files. Inspect every new image before approving an update. Only then rerun the
same test with `UPDATE_SNAPSHOTS=1`, followed by an ordinary comparison run.
Retain the six baseline `.png` files; `.new.png`, `.diff.png`, and `.old.png` are
diagnostic outputs, not baselines. No images are downloaded or post-processed.
