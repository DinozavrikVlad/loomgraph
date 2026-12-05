# Design

The look of the page `loomgraph view` writes. The tokens live in
`loomgraph/src/view/view.css`, in `:root` and `:root[data-theme="dark"]`;
this file names their roles and the rules around them.

## Colors

| Token | Light | Dark | Role |
| --- | --- | --- | --- |
| `--surface` | `#ffffff` | `#191919` | The canvas and fields |
| `--panel` | `#ffffff` | `#222222` | The bar, sheets, the legend, the details panel |
| `--panel-raised` | `#f4f4f4` | `#2c2c2c` | Hover, the picked segment, an open sheet's button |
| `--line` | `#d6d6d6` | `#3d3d3d` | Edges of panels and the bar |
| `--control-line` | `#858585` | `#737373` | Edges of fields and buttons, 3:1 against `--panel` and `--surface` |
| `--text` | `#191919` | `#efefef` | Text |
| `--text-2` | `#5c5c5c` | `#a8a8a8` | Counts, places, labels of fields |
| `--focus` | `#1757ac` | `#84b9f3` | The focus ring |
| `--selected` | `#1757ac` | `#84b9f3` | Checked boxes, selected text |
| `--on-selected` | `#ffffff` | `#0b0b0b` | Selected text on `--selected` |
| `--edge`, `--edge-strong` | text at 16% and 62% | text at 14% and 60% | Links, and the links of the node in focus |
| `--halo` | surface at 85% | surface at 85% | The ring behind a label on the canvas |
| `--shadow` | two of black at 8% | two of black at 40% | Under the parts that float: the cards, the details, the search's list, Fit |
| `--g1` to `--g7` | the palette below | the palette below | Folders, by size |
| `--g8` | `#8c8c8c` | `#8c8c8c` | The eighth folder, or "Other" |

The palette, `--g1` to `--g7`:

| | `--g1` | `--g2` | `--g3` | `--g4` | `--g5` | `--g6` | `--g7` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Light | `#257de0` | `#f47230` | `#00b894` | `#f2a600` | `#ee7fac` | `#008a17` | `#6a4ce2` |
| Dark | `#338ced` | `#e76624` | `#00a888` | `#d28e05` | `#e24d8b` | `#0aac23` | `#9887ef` |

Folders take hues in a fixed order, largest folder first, and never cycle:
up to eight folders each keep their own, the eighth the gray `--g8`; past
eight, the seven largest keep theirs and the rest fold into "Other", gray.
The hues come from a palette checked for color-blind readers in both themes;
text never takes a folder's color.

## Scales

- Space, on a 4 px step: `--space-1` 4, `--space-2` 8, `--space-3` 12,
  `--space-4` 16, `--space-6` 24.
- Type: `--text-s` 12, `--text-m` 14 (body), `--text-l` 16 (fields, the
  node's name), `--text-xl` 18 (the title). The system font (`--font`);
  places in the system monospace (`--mono`).
- Radius: `--radius-1` 6 (controls), `--radius-2` 10 (sheets and panels).
- Controls: `--control` 32 high, 44 under a coarse pointer. A row in a
  list (a check box, a folder): `--row` 28, 44 under a coarse pointer.
- Width of the settings card or column: `--panel-w` 300.
- Motion: `--fast` 120 ms for hover; the camera flies 240 ms. With reduced
  motion the layout settles before the first paint and the camera jumps.
- Opening: the graph starts at 0.4 of its fitted size in the middle and
  unfolds. The layout's first steps are a twentieth of a normal step and grow
  to a whole one as it cools (`OPENING_FIRST_STEP`), so the burst apart
  takes about 2 s and the graph comes to rest in about 6 s. The camera eases
  after it, zooming out at once when the graph would leave the window and in
  only once it is nearly still; nothing is ever cut by the window's edge.
  Any move of the view by the reader stops the camera.
- Fitting, on load and with Fit, puts the graph in the middle of the
  window; the settings card does not count, and the graph's edge may run
  under it (the owner's choice, 03.12.2026). The details panel and a sheet
  from the bottom do count.
- Highlight on the canvas: a node lights only after the pointer rests on it
  70 ms and goes out 120 ms after it leaves, so a pointer passing over the
  graph changes nothing. Nodes, links and labels fade to their new look,
  95% of the way in 150 ms in and 120 ms out; a label that wins or loses its
  place fades too. Nothing on the canvas changes in a single frame.

## Parts

- **Canvas** fills the page; the other parts float over it, 16 px from its
  edges. `mod.rs`, `view.css`.
- **Title**: the project's name and the counts, a small card at the top
  left.
- **Settings card**: 300 px at the top right. Its top row is the search,
  with its visible label "Find", and Settings, which folds the sections
  away and leaves the row. The sections, each a `details` whose head can
  be pressed (no chevron; hover shows it): Links and Nodes, check boxes
  for kinds of links and of nodes with their counts; Folders, open at
  first, the folders with their color and size, a folder pressed lights
  only its nodes (`aria-pressed`); View, the theme. A closed section's
  head says how much is on: "All" or "3 of 8". Rows are 28 px; the text
  of heads, rows and "Find" share one left edge, counts one right edge.
- **Search**: a combobox; arrows move through the matches, Enter selects,
  Esc closes, `/` focuses it. Up to 40 matches, names that start with the
  words first. Its list is at least 280 px wide. `view.js` "search".
- **Fit**: a button at the bottom right.
- **Details**: the selected node's kind and place, a switch to show only it
  and its links, and its links grouped by kind, each a button to the other
  end with how sure the link is (`via`). Under the title on the left, up to
  380 px wide; the camera keeps the node in the middle of what the details
  and the settings card leave free.
- **Below 768 px**: a bar at the top holds the title, Settings and Fit, and
  the search on its own row. Settings raises the settings as a sheet from
  the bottom, with its own title and Close; Esc closes it. The details are
  a sheet from the bottom too.
- **Graph**: node size grows with the root of its links; labels go to the
  most linked first and never overlap; the node in focus draws its links
  with arrows and dims the rest.

## Do not

- No color outside the token blocks, except the folder dots, which the
  script paints from the tokens, and the page's icon in `mod.rs`, which
  carries its own.
- No left stripe, no `·` separator, no arrows or chevrons to mean "click".
- No `outline: none`; focus is a 2 px outline, inside the edge of a control
  that has one.
- No script, style or font from the network: the page's policy allows only
  its own inline code, by hash.

## Departures from the shared principles

None.
