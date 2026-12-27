# Engine crates with changes of ours

Copies of `gpui-fast` and `gpui-fast-apple` 0.1.24 from crates.io (Apache-2.0, the license is in each), used through
`[patch.crates-io]` in `ade/Cargo.toml`. `grep -rn "Agent's change" ade/vendor` lists what differs:

- text stands on the pixel row Blink gives it (`gpui-fast/src/text_system/line.rs`,
  `src/fast/glyphs.rs`), and halves of a pixel round up as there (`src/util.rs`);
- layout keeps fractions of a pixel, to 1/64, through the whole tree, nested roots such as a list's rows too; only what
  is painted snaps to whole pixels. An element is still given its snapped bounds, and one that lays out children of its
  own takes the exact ones from `Window::exact_bounds` (`src/util.rs`, `src/window.rs`, `src/element.rs`,
  `src/fast/taffy.rs`, `text.rs`, `retained.rs`, `splice.rs`, `src/elements/list.rs`, `uniform_list.rs`,
  `container_query.rs`);
- `ListState::set_item_heights` says how high each row of a list will about be before it is drawn, and a jump past the
  end over such rows is laid out back from the end (`src/elements/list.rs`, `src/fast/list_height_hint.rs`); `bounds_for_item` counts the padding above;
- weight 500 of a macOS font is its medium face, not the regular one and 500 and 600 of the
  system font weigh exactly that (`gpui-fast-apple/src/fast/font_traits.rs`);
- `.transition_colors(duration)` on an element with an id moves its background, border, text color and opacity to a new
  value, as a CSS `transition` does (`gpui-fast/src/fast/transitions.rs`, `src/elements/div.rs`);
- text cut with an ellipsis keeps at least its first character and all others that fit, blanks and signs too, as
  `text-overflow` does
  (`gpui-fast/src/text_system/line_wrapper.rs`);
- `App::cover_text` paints over parts of every line of text, for Broadcast mode
  (`gpui-fast/src/text_system/covered.rs`, `line.rs`);
- `App::on_render_failure` draws something else for a view whose `render` panics (`gpui-fast/src/render_guard.rs`);
- with nothing focused, keys and modifier changes go to the element with the key context `Body`, as a page's go to its
  body, not to the root of the tree above it (`gpui-fast/src/window.rs`, `src/key_dispatch.rs`);
- `Window::inspect` records what a frame drew, and `.data(name, value)` names an element there, for the end to end tests (`gpui-fast/src/window/inspected.rs`,
  `src/element.rs`, `src/elements/div.rs`, `src/fast/text.rs`).

For a new version: copy the crates again, carry these over, and run `LOOK=pieces ade/web/look/run.sh both type_scale`.
