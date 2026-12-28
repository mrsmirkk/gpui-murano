gpui: Add liquid glass and backdrop blur on all platforms. `Styled::glass` draws a
`Glass` material that bends, disperses, blurs and tints what is painted beneath the
element, `Styled::backdrop_blur` only blurs it, and `Window::paint_glass` paints
glass in custom elements. Glass keeps transparent windows transparent.
