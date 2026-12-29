# Engine crates with changes of ours

Copies of `gpui-fast` and `gpui-fast-apple` 0.1.24 from crates.io (Apache-2.0, the license is in each), used through
`[patch.crates-io]` in `ade/Cargo.toml`. `grep -rn "Agent's change" ade/vendor` lists what differs:

- text stands on the pixel row Blink gives it (`gpui-fast/src/text_system/line.rs`,
  `src/fast/glyphs.rs`), and halves of a pixel round up as there (`src/util.rs`);
- layout keeps fractions of a pixel, cut to 1/64 as Blink cuts them, line heights of text too, through the whole tree, nested roots such as a list's rows too; only what
  is painted snaps to whole pixels. An element is still given its snapped bounds, and one that lays out children of its
  own takes the exact ones from `Window::exact_bounds`, one of another crate through `Window::with_exact_bounds` (`src/util.rs`, `src/window.rs`, `src/element.rs`,
  `src/fast/taffy.rs`, `text.rs`, `retained.rs`, `splice.rs`, `src/elements/list.rs`, `uniform_list.rs`,
  `container_query.rs`);
- how far a scroll container scrolls comes from exact sizes, so one that fits does not scroll by a pixel
  (`src/elements/div.rs`), and a line under text ends on the nearest device pixel (`src/window.rs`);
- `ListState::set_item_heights` says how high each row of a list will about be before it is drawn, and a jump past the
  end over such rows is laid out back from the end (`src/elements/list.rs`, `src/fast/list_height_hint.rs`); `bounds_for_item` counts the padding above, and a row whose end
  shows there is drawn;
- weight 500 of a macOS font is its medium face, not the regular one and 500 and 600 of the
  system font weigh exactly that (`gpui-fast-apple/src/fast/font_traits.rs`);
- `.transition_colors(duration)` on an element with an id moves its background, border, text color and opacity to a new
  value, as a CSS `transition` does, and its `scale` as the web's buttons do; `set_default_transition` gives one to every
  control by its role, as the web's stylesheet does (`gpui-fast/src/fast/transitions.rs`, `src/elements/div.rs`);
- text cut with an ellipsis keeps at least its first character and all others that fit, blanks and signs too, as
  `text-overflow` does, by the width they have together
  (`gpui-fast/src/text_system/line_wrapper.rs`, `src/fast/truncation.rs`);
- `App::cover_text` paints over parts of every line of text, for Broadcast mode
  (`gpui-fast/src/text_system/covered.rs`, `line.rs`);
- `App::entity_count` counts what is alive, `App::entity_types` by type in a debug build (`gpui-fast/src/app.rs`);
- `App::on_render_failure` draws something else for a view whose `render` panics (`gpui-fast/src/render_guard.rs`);
- `.backdrop_blur(radius, saturation)` blurs what lies under an element, `backdrop-filter`, and every shadow is cut
  out where its element stands, as in CSS (`gpui-fast/src/fast/backdrop.rs`, `src/style.rs`, `src/window.rs`,
  `gpui-fast-apple/src/fast/backdrop.rs`, `fast/frame.rs`, `fast/rounded_clip.rs`, `src/metal_renderer.rs`,
  `src/shaders.metal`). Only the Metal renderer does it: `blurs_backdrops()` says so;
- an element can have an `outline`, a `picture` over its background color and, with `.style_last(…)`, a style over all
  its others, as an `!important` rule is (`gpui-fast/src/fast/decoration.rs`, `src/style.rs`, `src/elements/div.rs`);
- `TextSystem::set_thickens_glyphs` turns the smoothing that thickens glyphs on macOS on and off while the app runs
  (`gpui-fast-apple/src/fast/text_system.rs`, `src/text_system.rs`);
- the font feature `kern` 0 turns kerning off, which Core Text does only for an attribute of the text
  (`gpui-fast-apple/src/text_system.rs`);
- a text's line height is not rounded to a whole pixel (`gpui-fast/src/style.rs`);
- a line of text ends where Blink ends it, not after a path's slash (`gpui-fast/src/text_system/line_breaks.rs`,
  `line_wrapper.rs`), and in centered text the blank it ends with hangs outside (`line.rs`);
- `Window::set_interface_scale` draws a window's interface larger or smaller than the platform's pixels, as a browser
  zooms a page; places and events are turned over where they pass between the two (`gpui-fast/src/fast/scaled.rs`,
  `src/fast/misc/reentrant_window.rs`, `src/window.rs`, `src/platform.rs`, `src/fast/beyond_window`), and on macOS the
  letters are spaced and drawn for the size they are seen at (`PlatformTextSystem::set_text_scale`,
  `gpui-fast-apple/src/text_system.rs`);
- Apple's emoji are as wide and as large as Blink has them, not enlarged under 24 px (`gpui-fast-apple/src/text_system.rs`);
- with nothing focused, keys and modifier changes go to the element with the key context `Body`, as a page's go to its
  body, not to the root of the tree above it (`gpui-fast/src/window.rs`, `src/key_dispatch.rs`);
- `Window::inspect` records what a frame drew, and `.data(name, value)` names an element there, for the end to end tests (`gpui-fast/src/window/inspected.rs`,
  `src/element.rs`, `src/elements/div.rs`, `src/fast/text.rs`);
- `Window::points_at_text` and `Window::type_at` let a middle click paste into the field it hits, and
  `Window::lend_input_handler` lets the end to end tests compose text (`gpui-fast/src/window.rs`, `src/platform.rs`);
- a focus shows from the start of the window and from a key until the pointer is pressed, not until it moves, as `:focus-visible`
  (`Window::focus_is_visible` in `gpui-fast/src/window.rs`, `src/elements/div.rs`), and what the program focuses from a
  field of text shows it too (`Window::takes_focus_from_field`);
- what lies under the pointer stays hovered after a key press, as in a page (`gpui-fast/src/fast/layers/hover_freeze.rs`,
  `lists.rs`, `src/window.rs`);
- a debug build can hold the clock its timers and animations go by and move it on by hand, for the frame by frame
  comparison of movements (`gpui-fast/src/fast/held_clock.rs`, `src/platform_scheduler.rs`, `src/gpui.rs`);
- `.scale(…)` paints an element and what is in it smaller or larger, as CSS does; its layout and where the pointer
  meets it stay (`gpui-fast/src/fast/element_scale.rs`, `src/scene.rs`, `src/style.rs`, `src/elements/div.rs`), and what
  is drawn so is not kept for the next frame (`src/fast/retained.rs`, `splice.rs`, `layers`);
- `.fade(…)`, `.fade_blurred(…)` and `.translate(…)` fade, blur and move an element with all that is in it as one
  picture, as `opacity`, `filter` and `transform` do in a page, and so does `.opacity(…)` (`gpui-fast/src/fast/backdrop.rs`,
  `src/fast/element_scale.rs`, `gpui-fast-apple/src/fast/backdrop.rs`). Without the Metal renderer each thing in it
  fades by itself and nothing blurs;
- dashed borders have Chromium's pattern, 3 and 2 widths under 3 pixels of width and 2 and 1 over it, along the middle of the
  border (`gpui-fast-apple/src/shaders.metal`);
- what moves so stands between the pixels of the screen, and its edges are smoothed there (`src/shaders.metal`);
- a transition mixes its colors in oklab, moves shadows too, and does so by other rules where they are asked for:
  `.transition_eased(…)` along CSS's `ease`, `.transition_opacity_alone(…)`, `.transition_no_shadow()` and
  `.press_pace(…)` for how a button goes down and up (`gpui-fast/src/fast/transitions.rs`);
- blanks at the end of a wrapped line hang past its edge (`gpui-fast/src/text_system/line_layout.rs`,
  `line_wrapper.rs`);
- `ViewElement::view` gives the view a component was made of (`gpui-fast/src/view.rs`);
- `Window::with_glyph_transformation` is public, for text on a tilted ground (`gpui-fast/src/fast/glyph_transform.rs`),
  and so is `Window::with_element_opacity`, for a picture that fades across its width (`src/window.rs`);
- a tab group stands among its siblings of the same tab index where it was painted, as in a page, not after all of them
  (`gpui-fast/src/fast/tab_stop.rs`);
- a window on macOS is in sRGB, so a wide screen shows its colors as a browser does, and a picture with a color profile
  is taken from it to sRGB (`gpui-fast-apple/src/metal_renderer.rs`, `gpui-fast/src/image_color.rs`);
- `.aria_current()` marks the element that stands for what is shown (`gpui-fast/src/elements/div.rs`);
- every control the keyboard reaches shows a ring the app gives by its role with `set_focus_ring`, unless it
  `draws_own_focus_ring()` (`gpui-fast/src/fast/focus_ring.rs`, `src/elements/div.rs`, `src/window.rs`);
- what Tab moves to is scrolled into view, by boxes and lists alike (`gpui-fast/src/fast/reveal.rs`, `src/elements/div.rs`,
  `src/elements/list.rs`, `src/window.rs`);
- `Window::draw_again` draws a frame anew before it is seen, for one whose measured sizes change what it shows, and
  `Window::has_focus` says whether something on screen has the keyboard (`gpui-fast/src/window.rs`);
- it builds without its feature `test-support` too (`gpui-fast/src/elements/div.rs`, `src/window/inspected.rs`,
  `src/fast/misc/idle_frame_power.rs`);
- `App::read_windows_with` has the pictures of the end to end tests read from the window system where the renderer cannot
  read its frame back, on Linux (`gpui-fast/src/window_picture.rs`, `src/window.rs`);
- a text's strike and ground stand where the browser has them (`gpui-fast/src/text_system/line.rs`).

For a new version: copy the crates again and carry these over.

Their own tests run in a copy outside the workspace. `gpui-fast/Cargo.toml` gets an empty `[workspace]`,
`static_assertions = "1"` among its dev-dependencies and a `[patch.crates-io]` with
`gpui-fast-apple = { path = "../gpui-fast-apple" }`, and beside its `src` lie the folders `examples` and `test_fonts` of the
crate as published; `cargo test --lib --features test-support` runs them. `gpui-fast-apple/Cargo.toml` gets an empty
`[workspace]`, a `[patch.crates-io]` with `gpui-fast = { path = "../gpui-fast" }` and the features `CVBase` and `bitflags`
of `objc2-core-video`; beside the crates lie a link `gpui` to `gpui-fast` and `gpui_platform_linux` from its repository.
`RUST_MIN_STACK=67108864 cargo test --lib --features test-support,font-kit` runs those: a debug build of a hundred nested
clips needs more than a test thread's 2 MB since elements carry the additions above.
