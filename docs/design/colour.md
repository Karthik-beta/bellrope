# Colour

The palette is called Daylight: silver, ink and one signal. The maintainer chose it on 27 December 2026 over a green and a dark blue version. The values come from [`tokens.css`](tokens.css), which wins if this page differs.

## Why these colours

- **Silver and ink** are calm, so the page is quiet until something happens. Many developer tools are dark, and a light page stands apart from them.
- **Signal orange** is the colour of safety equipment, and is easy to find on silver. It is rare on purpose: if it is everywhere, it no longer means "live".
- **Alarm red** is for what went wrong. It is darker than the orange and leans towards crimson, so the two are easier to tell apart. A word always stands with both.

## Palette

| Name | Value | Use |
| --- | --- | --- |
| Silver | `#e9edf1` | The top of the sky, quiet blocks |
| Silver, mid | `#dde3e9` | The middle of the sky, second buttons |
| Silver, deep | `#c6cfd8` | The bottom of the sky |
| Paper | `#f7f9fb` | The background for reading |
| White | `#ffffff` | Panels, and text on dark surfaces |
| Ink | `#141b2b` | Text, main buttons, an answered alert |
| Night | `#0f1524` | Dark sections |
| Code | `#090d18` | Command blocks |
| Raised | `#1f2b47` | A strip or a chosen item on a dark surface |
| Dusk | `#2b3a5c` | Dots and lines that show what is done |
| Slate | `#4a5568` | Quieter text, the edges of fields |
| Wire | `#8d9aab` | Strands, and quiet text on the code surface |
| Line | `#cfd7df` | Thin lines between things |
| Pale | `#c5cfde` | Quieter text on dark surfaces |
| Signal | `#ff5a1f` | A live alert, or the thing you point at |
| Wash | `#ffd9c9` | The glow around a signal dot |
| Alarm | `#b3123c` | Unanswered, crashed or rejected |

About nine tenths of a page is silver, paper and ink. A normal view has one orange thing.

## Pairs that pass for text

Contrast is worked out with the [WCAG 2.2 formula](https://www.w3.org/TR/WCAG22/#dfn-contrast-ratio) and rounded down. Text needs 4.5.

| Text | On | Contrast |
| --- | --- | --- |
| Ink | White | 17.1 |
| Ink | Paper | 16.2 |
| Ink | Silver | 14.6 |
| Ink | Silver, mid | 13.2 |
| Ink | Silver, deep | 10.9 |
| Ink | Signal | 5.5 |
| Slate | White | 7.5 |
| Slate | Paper | 7.1 |
| Slate | Silver | 6.3 |
| Slate | Silver, deep | 4.7 |
| White | Ink | 17.1 |
| White | Night | 18.2 |
| White | Raised | 14.0 |
| White | Alarm | 6.8 |
| Pale | Night | 11.5 |
| Pale | Code | 12.3 |
| Wire | Code | 6.7 |
| Alarm | White | 6.8 |
| Alarm | Silver | 5.8 |

## Pairs to avoid

| Pair | Contrast | Instead |
| --- | --- | --- |
| Orange text on white | 3.1 | Ink text, with an orange dot beside it |
| White text on orange | 3.1 | Ink text on orange |
| Orange outline on paper | 2.9 | An ink outline. Orange works on night, at 5.8 |
| Orange shape on silver | 2.6 | Allowed only beside a word that says the same |
| Wire text on white | 2.8 | Slate |

## States

| State | Background | Text |
| --- | --- | --- |
| Waiting | Silver, mid | Ink |
| Calling | Signal | Ink |
| Answered | Ink | White |
| Unanswered | Alarm | White |

There is no green for "good". An answered alert is still open, so it looks settled and not finished.

## Adding a colour

Don't, if a role already covers it. Otherwise add the value to `tokens.css`, give it a role, add it to this page with its contrast, and say in the pull request why no existing colour works.
