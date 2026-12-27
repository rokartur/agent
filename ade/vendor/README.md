# Engine crates with changes of ours

Copies of `gpui-fast` and `gpui-fast-apple` 0.1.24 from crates.io (Apache-2.0, the license is in each), used through
`[patch.crates-io]` in `ade/Cargo.toml`. `grep -rn "Agent's change" ade/vendor` lists what differs:

- text stands on the pixel row Blink gives it (`gpui-fast/src/text_system/line.rs`,
  `src/fast/glyphs.rs`), and halves of a pixel round up as there (`src/util.rs`);
- layout keeps fractions of a pixel, to 1/64, and text starts between two pixels where they put it; boxes still snap to
  whole ones when painted (`src/util.rs`, `src/fast/taffy.rs`, `src/fast/text.rs`, `src/window.rs`);
- weight 500 of a macOS font is its medium face, not the regular one and 500 and 600 of the
  system font weigh exactly that (`gpui-fast-apple/src/fast/font_traits.rs`);
- `.transition_colors(duration)` on an element with an id moves its background, border, text color and opacity to a new
  value, as a CSS `transition` does (`gpui-fast/src/fast/transitions.rs`, `src/elements/div.rs`);
- text cut with an ellipsis keeps at least its first character, as `text-overflow` does
  (`gpui-fast/src/text_system/line_wrapper.rs`);
- `App::cover_text` paints over parts of every line of text, for Broadcast mode
  (`gpui-fast/src/text_system/covered.rs`, `line.rs`);
- `Window::inspect` records what a frame drew, and `.data(name, value)` names an element there, for the end to end tests (`gpui-fast/src/window/inspected.rs`,
  `src/element.rs`, `src/elements/div.rs`, `src/fast/text.rs`).

For a new version: copy the crates again, carry these over, and run `LOOK=pieces ade/web/look/run.sh both type_scale`.
