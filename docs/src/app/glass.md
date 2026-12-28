---
title: "Glass, Blur, and Transparency"
description: "Draw liquid glass, blur what is behind an element, and make windows transparent."
---

# Glass, Blur, and Transparency

Glass shows what was painted before it. It works the same on every platform
and doesn't need a transparent window. To see it, run the [glass example][example]:

```sh
cargo run -p gpui --example glass
```

## Give an element glass {#give-an-element-glass}

Call `glass` on any styled element. The glass is drawn behind the element's
background, if it has one, and follows its corner radii:

```rust
use gpui::{Glass, div, prelude::*, px};

div()
    .px_4()
    .py_2()
    .rounded_full()
    .glass(Glass::regular())
    .child("Play")
```

Start from one of these materials:

| Material           | Use it for                                       |
| ------------------ | ------------------------------------------------ |
| `Glass::regular()` | Controls and panels. Text on it stays readable.  |
| `Glass::clear()`   | Controls over photos and video.                  |
| `Glass::thick()`   | Large panels, such as sidebars and dialogs.      |
| `Glass::lens()`    | Magnifying glasses and sliders. It doesn't blur. |

Then adjust it with methods such as `tint`, `blur_radius`, `refract`, `dispersion`, and
`glow`, or set the fields of `Glass`. To animate between two materials, use `Glass::lerp`.

Glass is light or dark depending on the window's appearance. If what is
behind it doesn't follow the appearance, choose with `scheme`.

## Only blur {#only-blur}

`backdrop_blur` works like the CSS filter `backdrop-filter: blur()`. Add a
translucent background to tint it:

```rust
div()
    .rounded(px(12.))
    .backdrop_blur(px(12.))
    .bg(gpui::white().opacity(0.4))
```

## Make the window transparent {#make-the-window-transparent}

Set `window_background` in `WindowOptions`, or call
`Window::set_background_appearance` later:

- `Transparent` shows the desktop wherever the window doesn't paint.
- `Blurred` blurs the desktop there, if the system can.

| Platform       | `Blurred`                                                               |
| -------------- | ----------------------------------------------------------------------- |
| macOS, Windows | Supported                                                               |
| Wayland        | Compositors with `ext-background-effect-v1` or KDE's blur protocol      |
| X11            | Compositors that support `_KDE_NET_WM_BLUR_BEHIND_REGION`, such as KWin |
| Web            | Blurs the page behind the canvas                                        |
| iOS            | Not supported                                                           |

Only the system can blur the desktop, so a window stays transparent, with a sharp
desktop behind it, under other Wayland compositors, such as Sway. When people turn on
"Reduce transparency" on macOS, or when Windows turns its effects off, a `Blurred`
window gets a plain color instead. Keep text readable in each case: paint a
background that is mostly opaque.

Glass in such a window leaves it transparent, but can only bend and blur what
the window itself paints. Applications can't read the desktop behind them.

## Keep it fast {#keep-it-fast}

A window without glass is drawn as fast as by the original GPUI, but preparing its
frames takes 1–2% more processor time.

Glass side by side, such as a row of buttons, is drawn together, so many pieces cost
little more than one. Such pieces don't show each other, and their shadows fall
beneath all of them.

Each glass on top of other glass needs another copy of what is beneath it, so
avoid deep stacks. Large blur radii cost little more than small ones.

[example]: https://github.com/mrsmirkk/gpui-murano/blob/glass/crates/gpui/examples/glass.rs
