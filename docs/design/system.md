# Design system

How Bellrope looks, moves and speaks. The maintainer chose the palette on 27 December 2026. Everything else is a draft for review.

**Nothing uses it yet.** Phase 0 has no interface, and a landing page, documentation site and logo are [out of its scope](../prd.md). This page doesn't decide how the pager behaves. The example words and names only show the style.

| You need | Read |
| --- | --- |
| A colour, and what may go on it | [Colour](colour.md) |
| The name of a token | [Design tokens](tokens.md) |
| The values to import | [`tokens.css`](tokens.css) |
| To see it all | Open [`reference.html`](reference.html) in a browser, from a copy of the repository |

## The idea

A rope is many strands that hold together. Bellrope shows that as **one live line**: a signal that travels until a person answers. The rule is to keep the idea and drop the antique, so there are no brass bells, wood, sepia or vintage fonts.

## Principles

When two designs both look good, these decide.

1. **Show it working.** A claim comes with something to try, or with its evidence. Nothing is there only to fill space.
2. **Orange means live.** It marks a live alert, or the one thing you point at. If nothing is live, the page is silver and ink.
3. **Clear at three in the morning.** The reader may have been woken up. Use one main action, large type and plain words, and never colour alone.
4. **Admit the limits.** Say what is proven, what is only tested and what is trusted.

## The live line

The one signature element. It always shows a real state and is never decoration. A page has one, or two at most.

| State | The line | The label |
| --- | --- | --- |
| Waiting | Ink, almost still | Waiting for an alert |
| Calling | An orange signal travels along it, and starts again | Contacting people |
| Answered | Orange along its whole length, and steady | Maya has it |
| Unanswered | Alarm red, and it stays that way | Unanswered |

The strands run from many on one side to one on the other. A label in words always stands beside the line, because the line alone tells a blind reader nothing.

## The mark

A cut through a rope: six strands around one live core. The file is [`mark.svg`](mark.svg).

- It is a proposal. Nobody has checked it against other companies' marks, and [no trademark check was done for the name](../prd.md) either.
- Keep the core orange. The strands are ink on light surfaces and white on dark ones.
- Leave space around it of at least one strand's width. The smallest size is 16 pixels.
- Don't turn, outline, stretch or animate it.

## Type

**Hanken Grotesk** is for everything people read. **Spline Sans Mono** is for code only, and not for labels or numbers. Both are free under the SIL Open Font License. A public site should serve the font files itself, so that readers' addresses don't go to another company.

| Use | Size token | Weight | Notes |
| --- | --- | --- | --- |
| Headline | `--size-headline`, up to 96 px | Light, 300 | Once on a page |
| Section | `--size-section`, up to 69 px | Light, 300 | A short sentence |
| Title | `--size-title`, 30 px | Medium, 500 | Inside a page or panel |
| Lead | `--size-lead`, up to 21 px | Regular, 400 | One short paragraph under a heading |
| Text | `--size-text`, 18 px | Regular, 400 | At most 80 characters on a line |
| Small | `--size-small`, 16 px | Regular, 400 | The smallest size for reading |
| Code | `--size-code`, 15 px | Regular, 400 | Commands, code and answers |

Large type is light, and small type is never lighter than regular. Write in sentence case. Don't use capitals for labels, and don't pick out one word of a headline in another colour or weight.

## Layout

- Text starts at the left. Centre nothing longer than a label.
- Each section does one job. If it has nothing to show or try, join it to another.
- Pages and sections have square edges and run the full width. Text keeps to `--measure`.
- A panel holds something that works, such as a tool or a screen. Ordinary text sits on the page, separated by space or a thin line. Don't cut text into rows of cards.
- Below 860 pixels, columns stack. Nothing scrolls sideways except code.

## Parts

**Buttons.** The label says what happens: "Send a test alert". One main button in each view, and the others use the second style. A button is at least 44 pixels high.

**State labels.** One for each state in the table above, with the `--state-` tokens. The word carries the meaning, and the colour supports it.

**The record.** What happened, in order, with the time first. The newest entry has the orange dot. Entries are added and never rewritten.

**Fields.** The label stands above the field and stays visible. Help stands below it. An error replaces the help and says how to fix it.

**Command block.** The command, its answer, and a button to copy it. If the page runs it, the page says whether the server is real or simulated.

**Tables.** Lines between rows, and none between columns. The first column is strong.

## Motion

- Things move because a person acted or a state changed. Nothing fades in while scrolling.
- Controls use `--motion-quick`. Larger changes use `--motion-settle`.
- When a device asks for less motion, the live line shows each state as a still picture, and nothing is lost.
- Stop drawing what can't be seen.

## Words

The [style guide](../guides/style.md) applies to the product too.

| Write | Not |
| --- | --- |
| Nobody answered. Marked unanswered | Oops! Something went wrong |
| Proven for every possible input | Bulletproof reliability |
| Send a test alert | Get started |
| It can't be used yet | Coming soon |

An action keeps its name everywhere. The button "Send a test alert" leads to "Test alert sent".

## Accessibility

The target is [WCAG 2.2](https://www.w3.org/TR/WCAG22/) at level AA. No page has been audited yet.

- Text has a contrast of at least 4.5, and lines and icons that carry meaning at least 3. [Colour](colour.md) lists the pairs that pass.
- Everything works with a keyboard, and the focus outline is always visible: ink on light surfaces, orange on dark ones.
- A change of state is announced to screen readers.
- Nothing depends on colour, sound or motion alone.

## Not decided yet

- A dark theme. An on-call tool is often used at night, so the product will probably need one.
- Icons, charts and email.
- Whether the mark is kept.
- How the tokens reach a site or an app. There is no package.
