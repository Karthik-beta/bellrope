# Design tokens

A token is a named value, such as a colour or a size. They are CSS variables in [`tokens.css`](tokens.css), which is the only source.

## Use them

```html
<link rel="stylesheet" href="tokens.css" />
```

```css
.button {
  background: var(--action);
  color: var(--action-text);
  border-radius: var(--radius-control);
  transition: background-color var(--motion-quick);
}
.button:hover {
  background: var(--action-hover);
  color: var(--action-hover-text);
}
.button:focus-visible {
  outline: var(--focus-width) solid var(--focus);
  outline-offset: var(--focus-gap);
}
```

## Two layers

1. **Palette** names say what a colour is: `--color-ink`.
2. **Role** names say what it is for: `--text-main`.

Use roles in pages and components. A later dark theme then changes the roles in one place. Use a palette name directly only where a role would say nothing, such as the strands of the live line.

## Groups

| Group | Tokens start with | Holds |
| --- | --- | --- |
| Palette | `--color-` | Every colour, explained in [Colour](colour.md) |
| Surfaces | `--surface-` | Page, panel, quiet block, dark section, code, sky |
| Text | `--text-` | Main and quiet text, on light and on dark |
| Actions | `--action` | Main and second buttons, and their pointed-at state |
| States | `--state-` | Waiting, calling, answered and unanswered, each with its text colour |
| Edges | `--edge`, `--focus` | Lines, field edges, errors and the focus outline |
| Type | `--font-`, `--weight-`, `--size-`, `--leading-`, `--tracking-`, `--measure` | Fonts, weights, sizes, line heights, letter spacing and line length |
| Space | `--space-` | Eight steps, the page margin and the space between sections |
| Shape | `--radius-`, `--shadow-` | Three corners and one shadow |
| Motion | `--motion-` | Two speeds, which become zero when a device asks for less motion |

## Space

| Token | Value | Typical use |
| --- | --- | --- |
| `--space-1` | 4 px | Between an icon and its edge |
| `--space-2` | 8 px | Between a label and its field |
| `--space-3` | 12 px | Between buttons |
| `--space-4` | 16 px | Between paragraphs |
| `--space-5` | 24 px | Inside a small panel |
| `--space-6` | 32 px | Between groups |
| `--space-7` | 48 px | Between a heading and its tool |
| `--space-8` | 64 px | Between the parts of a document |
| `--space-page` | 20 to 72 px | The left and right margin of a page |
| `--space-section` | 72 to 150 px | Above and below a section |

## Shape

| Token | Value | Use |
| --- | --- | --- |
| `--radius-control` | Fully round | Things you press, and state labels |
| `--radius-inner` | 12 px | Fields and small blocks |
| `--radius-panel` | 20 px | Panels |
| `--shadow-screen` | Large and soft | A picture of a screen, and nothing else |

CSS variables don't work inside media queries, so the width where columns stack is written out: 860 pixels.

## Change them

1. Change `tokens.css`, and the page that explains the value.
2. If a colour changed, work out its contrast again. `reference.html` shows it for the main colours.
3. Open `reference.html` and look at every part, on a wide and a narrow window.

**Done when** the pull request shows a picture from before and after.

No check compares these pages with `tokens.css` yet, so a reviewer has to.
