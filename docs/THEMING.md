# Theming & UI customization

You can customize almost everything in Nebulon's UI from **Settings → Appearance**, and the changes preview live. This page covers the knobs, custom CSS, and how to contribute a theme.

## Built-in options

| Option | Values |
|---|---|
| Theme | Nebula, Graphite, Midnight, Ember, Daylight (light), High contrast |
| Accent | Any color; overrides the theme's accent everywhere, including the terminal cursor |
| Density | compact / comfortable / spacious (row and header heights) |
| UI text size, UI font | Any installed font |
| Terminal font, size, line height, cursor style, blink | |
| Sidebar position | left / right |
| Pane gap, corner radius | px |
| Show / hide | role chip, model chip, permission-mode chip, folder path, sidebar legend, status bar |
| Reduce motion | disables pulsing/blinking indicators |
| Shortcuts | **Settings → Keyboard**: click a shortcut, then press a new one. Every app shortcut must include Ctrl (⌘ on macOS) so normal terminal keys keep reaching your shell. |

You can also switch themes from the command palette (`Ctrl/⌘+Shift+P` → "Theme: …").

## Custom CSS

Settings → Appearance → *Custom CSS* is applied after everything else. All colors and sizes are CSS variables:

```css
:root {
  --bg: #0b0a10;        /* terminal + main background */
  --panel: #111018;     /* sidebar, headers */
  --panel2: #17151f;    /* hover / secondary surfaces */
  --raise: #1f1c2a;     /* buttons, chips */
  --border: #262234; --border2: #353048;
  --text: #e8e6f0; --muted: #8e89a3;
  --accent: #9b87f5; --accent2: #5ad1e6;
  --ok: #3ecf8e; --warn: #f5b544; --danger: #f2557a; --work: #6f9cff;
  --radius: 8px; --gap: 6px; --row-h: 28px; --head-h: 34px; --ui-size: 13px;
}
```

Examples:

```css
/* Bigger, bolder session names */
.srow .name, .pane-head .name { font-weight: 650; }

/* Hide the per-pane toolbar until hover */
.pane .tools { opacity: 0; } .pane:hover .tools { opacity: 1; }

/* Make skip-permission panes impossible to miss */
.pane.danger { border-width: 3px; }
```

Custom CSS only changes the UI chrome. Terminal colors come from the theme's `term` palette.

## Contributing a theme

Themes live in [`src/themes.ts`](../src/themes.ts). Each one is a single object:

```ts
{
  id: "aurora", name: "Aurora", dark: true,
  ui:   { bg, panel, panel2, raise, border, border2, text, muted, accent, accent2, ok, warn, danger, work },
  term: { background, foreground, cursor, selectionBackground, black, red, green, yellow, blue, magenta,
          cyan, white, brightBlack, brightRed, …, brightWhite },
}
```

Guidelines:

- Use original names and palettes. Don't copy trademarked theme names.
- `term.background` should equal `ui.bg` so panes look seamless.
- Check contrast: body text against `bg`, and `muted` against `panel`, should meet WCAG AA (4.5:1).
- Add a screenshot to your PR showing the cluster view, the settings dialog and a Claude session.
