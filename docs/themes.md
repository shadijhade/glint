# Themes: how Glint's look is kept, drawn and shared

A **theme** is everything about how Glint's window looks: its colors, light, scene, pattern and weather, its corners and icons, where its tabs, sidebar and toolbar are, what is stuck on it, and its fonts. This page is for people who work on Glint's code. How to make one and offer it to everyone is in the [guide](https://github.com/shadijhade/glint-themes/blob/master/GUIDE.md) of [glint-themes](https://github.com/shadijhade/glint-themes), and all that a theme's file can say is in its [list of options](https://github.com/shadijhade/glint-themes/blob/master/OPTIONS.md).

Three rules hold for all of it:

1. **A theme holds looks only.** No path, no command, no shortcut, no link and no picture file. That is why a stranger's theme can be tried with one press. An option that breaks this doesn't belong in a theme.
2. **Every default is Glint as it comes.** Somebody who chooses nothing sees no difference. A new option gets a default that draws what was drawn before.
3. **What is written stays readable.** A theme names a few colors and Glint works out the rest. Text that can't be read on the colors chosen (below 4.5:1, or 3:1 for signs) is brought to where it can.

## Where a look is kept

| What | Where |
| :--- | :--- |
| `Style` | `crates/glint-model/src/style.rs` and `style/`: every choice there is, as plain data |
| `ThemeFile` | `style/file.rs`: a name, an author, a line about it, tags, the mode, the fonts and a `Style`. The file people share |
| The look Glint has now | `Settings::style`, with the theme mode, the backdrop, the fonts, the weight of text and the stripes beside it. `ThemeFile::of` takes them out of the settings and `ThemeFile::put_on` puts them in |
| The themes a person saved | `Settings::themes` |
| What the gallery remembers | `AppState::theme_memory` (`store/theme_memory.rs`): the favorites, what was worn lately, and the mode the person had before a theme for one mode brought its own |

Only what isn't the default is written, so a file says what somebody chose and nothing else. Reading is lenient, as with all settings: a value Glint doesn't know (from a later version, or a slip in a file edited by hand) is left out and the rest is taken. `ThemeFile::is_on` says whether a theme is the look there is.

### The parts of a `Style`

- **`light` and `dark`** are two `Palette`s, one for each mode. A palette's grounds (`window`, `title`, `sidebar`, `head`, `toolbar`, `preview`, `accent`, `selection`, `glow`) are `Fill`s (`style/fill.rs`): `#1b2430`, or `#1b2430 to #402040 at 90`, or several colors along a line, out of a point, round one or across a grid, with the colors between as screens mix them or as the eye does (`style/space.rs`): `oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135`, `radial(…)`, `conic(…)`, `mesh(3x3: …)`. `sheet` (the paper the files are on), `card` (what stands out from it), `panel` (what floats over the window) and `line` can be such fills too; the others are plain colors. A fill that a Glint from before these can't read is written twice: as the nearest one that it draws under its name, and as it is under `windowFill`, `sheetFill` and so on. A palette also has the colors of code, of changed lines and of the disk map (`syntax`, `treemap`; `style/syntax.rs`, `style/treemap.rs`), and what the theme says for that mode alone of what it otherwise says once for both (`style/apart.rs`: `"dark": {"glass": "all", "marks": "line"}`; `Style::resolved_for` gives the look of one mode).
- **Choices** are enums made with `choice!` (corners, density, tabs, sheet, icons, rows, tiles, scene, weather…). The macro gives each its word in the file, its name on screen and its default.
- **`stickers`** (`style/sticker.rs`): up to 64. Each has a `Motif` (a Lucide sign, an emoji, a few words, one of Glint's drawings, `art:cat-sleeping`, or one of the theme's own, `own:moon`), which layer it is on (behind everything, under the files, on the folder's head, on that and out over its top, in the sidebar, on top), which of nine places it keeps to, an offset, a size, a turn and a color. It can move (`Moves`: it floats, drifts, glows, passes by, swings from a point of it (`pivot`), breathes, circles or bobs; `speed` and `reach` say how fast and how far), be several drawings shown one after another (`frames`, `fps`, `pingPong`), go a little with the pointer and with the list as it scrolls (`parallax`), be there in one mode alone (`mode`), say that it is never seen in a mirror (`mirrors: false`, for one with letters in it), and how wide the part it is on has to be for it to be there (`room`). At the top or the foot of the sidebar it can have its place for itself (`keepsClear`): the rows there begin under it or end over it, and where it would take more than a third of a low sidebar, it isn't there (`kept_clear`).
- **`drawings`** (`style/drawings.rs`): up to 192 SVG drawings by name. Some names take the place of something Glint draws: `scene`, `pattern`, `head` (behind the folder's name; it is as high as the head and kept at its end, so it is drawn about 20 times as wide as it is high), `folder`, `folder-music`, `file-code`, `place-home`, a file by its ending (`ext-rs`), the two halves of an open folder (`folder-back`, `folder-front`), the window's own buttons (`btn-min`, `btn-max`, `btn-close`) and frames round a part (`frame-selected`…). A frame says with `<rect id="slice">` what of it is its middle: the corners keep their size and the sides stretch, or repeat with `data-repeat`. Any other is for stickers and the emblem. Each can have a version for one mode alone, which is there in that mode in place of the one for both: `scene-dark`, `folder-light`, `moon-dark` (`Drawings::in_mode`). The buttons at the sidebar's foot (`place-plugins`, `place-themes`, `place-settings`) have no names beside them, so a picture has to say which is which: a theme without these three has them drawn as its `place` with their signs, and as Glint's own where that has no `mark` or one smaller than two fifths of the drawing (`sidebar/foot.rs`).

- **How the parts are cut** (`style/sculpt.rs`): the shape of corners, for all and for rows, tabs, controls, panels, the sheet and the bar apart (`cornerShape`, `cornerShapeRows`…), what lines are drawn as and how wide (`lineStyle`, `lineWidth`), the room between cards (`cardGap`), the sidebar's rows and the lines of the tree (`railStyle`, `treeGuides`), tabs, meters and the parts of an address (`tabShape`, `meterStyle`, `crumbStyle`), and the letters of the folder's name (`headTracking`, `headEffect`).
- **What the glass is made of** (`style/material.rs`): `material` for all of it and `materials` for the sheet, the sidebar, the toolbar, what floats, cards, fields and the head apart: blur, refraction, the cut of the edge, dispersion, saturation, the rim and a finish, each a number within limits or a choice.
- **What is behind and over everything**: `backdropFx` (`style/shader.rs`) is a picture worked out for each dot, one of Glint's by name or the theme's own as at most 32 steps for a machine of eight registers, with no loops and no jumps; `postFx` (`style/postfx.rs`) is done to the picture of the whole window (an old screen, print, few colors, bloom, grain, a vignette); `emitters` (`style/emitter.rs`) are up to 8 kinds of specks that fall, rise or drift, 900 specks in all, each where it is from the time alone.
- **Other looks at other times and places**: `cycle` (`style/cycle.rs`) has two to six times of day with the colors the theme has then, and `moods` (`style/mood.rs`) has what is different in a kind of place (`pictures`, `music`, `code`, `recycle`…), which is what a place is for and never where it is. `Style::in_place` gives the look in one.

Where the window draws something else than a theme says: a `card`, a `panel` and a `line` that are blends are drawn in the one color half way through them (`Ground::middle`), since they are small and many. Tabs of another shape than `plain` are no part of the sheet (`Style::tabs_are_joined`). `headTracking` leaves writing alone that joins its letters, such as Arabic, and `treeGuides` a sidebar that opens under the pointer, whose rows move. A frame is drawn in the place of its part's own line. In the pictures of a window (`components/miniature/`) a backdrop stands still, nothing is done to the whole picture, and a name in a gradient is plain.

A color can be named by what it is for (`Role`: accent, text, folder…), so that a sticker or a drawing goes with whatever colors the theme has.

### A stranger's SVG

`Drawing::read` (`style/drawing.rs`) never keeps the file it is given. It understands shapes, groups, gradients, clips, masks and simple style sheets, and writes a new SVG out of the numbers, colors and words it understood. Text, pictures, links, scripts and anything that reaches out of the file can't get through, because nothing copies them. There are limits on size (64 KB), elements, depth and time. Colors can be written `@accent`, `@folder-60` (60 % of it on the window's color) or `@color` (the color of the thing drawn, such as the folder's own), and `<rect id="mark">` says where a folder's sign goes.

### Themes made for something else

`ThemeFile::import` is what every file goes through that somebody opens, drops or pastes. Where it isn't a theme of Glint, `style/borrowed.rs` reads it as a color theme of VS Code, a scheme of Windows Terminal or a base16 palette, and makes one: the background, the text, the accent and the colors of the syntax become those of the window, the files and the folders. Only colors are taken from them.

## From a `Style` to pixels

`glint_kit::theme` turns the settings into **tokens** (`theme::tokens(cx)`). Views read tokens and never ask what theme is on.

**Regions.** A part of the window can have colors of its own, such as a dark sidebar beside light files. `theme::region::on(Region::Rail, || …)` wraps what is drawn in that part, and `tokens(cx)` answers with the part's colors inside it, while its elements are made, laid out and painted. The vendored GPUI and gpui-component know of the region too, so the kit's buttons and boxes follow. What floats over the window (menus, tooltips, dialogs) always has the colors of the sheet. A new part that should be able to have its own colors is a new `Region` and a new field of `Palette`.

**What lies behind the window**, from the back to the front (`workspace/chrome/behind.rs`): the ground or a wallpaper, the light, the backdrop that is worked out, the scene, the pattern, the weather, the specks and the stickers that are behind everything. The files' sheet lies on that (`workspace/chrome/sheet.rs`), the stickers under the files on the sheet (those at its top as wide as the folder's head goes, which they often go on from, so not over the preview beside the files), the files, then the stickers on top and the film over everything. The sidebar has stickers of its own under its rows (`workspace/chrome/layout.rs`). What goes out of a head is drawn twice: on the head with the others there, and over it after the panes (`art::out_of_head`). The pointer goes through all of it.

**Pictures** (scenes, drawings, looks of icons) are SVGs whose colors are filled in for the theme and drawn to `RenderImage`s of the size they are shown at, off the UI thread where they are large, and kept in an LRU (`art/`). Scenes and patterns are faded, color by color, as far as the text on them needs. What is behind a folder's head is faded only as far as its words go (`art::Lettering`), and beyond them it is as it was drawn.

**Code** (`theme/code.rs`) is written in the colors of a theme's `syntax`, in its hues where it says none, as most editors give them out (words of the language purple, texts green), and else in the kit's own. A part of the window that is dark beside a light one has the kit's for the dark. All of them are made readable on what they are written on. The same colors are the same `HighlightTheme` each time, because what is colored already is kept for as long as its theme is. **The map of a disk** has the tone of a theme's `treemap` (`style/treemap.rs`): each kind of file has a color of its own, or they go with the accent, are shades of it, glow, are pale, or go from cold to hot with how much each takes up.

**Glass** (`theme/glass.rs`) shows what the window has painted beneath it, blurred and bent at its edges. A part of the window that can be made of it says which `Pane` it is with `.pane(Pane::Bar, fill, cx)`, in place of its fill, its line and its shadow, or `.floats(cx)` for what floats over the window. The kit's own menus and dialogs take it from `Theme::glass`. Text is read on every kind of glass whatever is behind it: black and white are brought closer together there (`Range`). With Windows' "Transparency effects" off, or in a contrast theme, all of it is filled as in a theme without glass. It is drawn by the vendored GPUI ([what was changed there](gpui/VENDOR.md)), with the optics of [rust-glass](https://github.com/MasterKPG/rust-glass).

**Carving** (`theme/sculpt.rs`). What corners are cut as is the window's own (`Window::set_corner_shape`), so nothing asks for it one by one; a thing that a theme can cut another way says which it is with `.cut_as(Cornered::Rows, cx)`. `.ruled(cx)` draws a part's lines as the theme draws lines, and as wide. A frame of the theme's (`art::frame(Frame::Card, cx)`, `art/frame.rs`) is put into its part over all of it, in nine slices, and lets the pointer through; the part leaves its own line out then. gpui-component's buttons, fields and menus get their cut and their frames through `Theme::carved`, which the kit fills when a theme is put on and which is empty for a theme that says none.

**The backdrop and the whole picture** (`art/backdrop.rs`). A backdrop's steps run on the graphics card, for every dot of the window, and never plainer than the text on the window allows (`as_much`). What is done to the whole picture (`art::post_effects`) is one pass over the finished frame, put into a window once. Neither is there while Windows has its transparency effects off or a contrast theme on, and a backdrop stands still while Windows' animations are off. Specks (`art/particles.rs`) are drawn per part of the window (`StickOn`), each where it is from which one it is and from the time alone.

**What moves**, the weather (`art/weather.rs`), the specks and the stickers that do (`Sticker::moved`), follows from the time alone and keeps nothing. All of it goes by one clock, which stands still while the window isn't in front, and when Windows' animations are off.

**A view that draws its own marks** takes them from the theme, so that all lists agree:

| For | Use |
| :--- | :--- |
| What is selected | `theme::selected_mark(away, cx)` |
| The tab, folder or place shown | `theme::here_mark(cx)` |
| The fill of a card or a part of the window | `kit::joined::{sheet_fill, part_fill, body_fill}` |
| Corners | the radii of `theme::size`, which are as round as was chosen, and `.cut_as(Cornered::…, cx)` where the theme can cut the thing another way |
| Lines round a part | `.ruled(cx)` after its borders, or `art::frame(Frame::…, cx)` in their place |
| Room between cards | `theme::card_gap(cx)` |
| A bar that fills up | `kit::meter` |
| Numbers | `.numbers(cx)`, which sets them in the font chosen for them |
| Heights of rows | `Style::density` through `Density::row` |
| Shadows | `theme::elevation::{raised, floating}` |
| What can be of glass | `.pane(…)` and `.floats(cx)` of `theme::glass` |
| Durations | `theme::motion` |

## What there is to choose

`crates/glint-views/src/components/style/` has the rows that Settings shows of the look, and a theme as a file.

- **`knobs.rs` says once what there is to choose.** A `Knob` has a name, what can be chosen and how it is read and written. Its row, its reset button, its place in Settings, and what "Point at a part" shows of it all follow from that.
- `stick.rs` has the stickers: what there is to choose about each (`stick/more.rs` has how it moves, its frames, near and far, and what is done with several at once), and the handles that move, size and turn them in the window itself (`stick/window.rs`). What they keep to while they are dragged is worked out in the model (`craft/snap.rs`).
- `point.rs` finds the part under the pointer through `kit::parts`, where each part of the window notes its place as it is drawn (`parts::probe`).
- `keep.rs` saves, shares, takes in and puts on themes. `live.rs` writes the look to a file, opens it in the editor and puts on what is saved there (**Settings → Themes → As a file**).

Themes out of nothing come from `glint_model::style::make`: a seed picks a family of looks, one cut of each facet and a story of colors that were chosen to go together. The same seed gives the same theme.

## The Theme Studio

The Studio is a [plugin](plugins.md) of its own in [glint-plugins](https://github.com/shadijhade/glint-plugins/tree/master/plugins/theme-studio), and has no more than any other plugin could have. Its code isn't a script but a program, `glint-theme-studio.exe`, which `crates/glint-studio` builds. Glint starts it once it has checked the signature ([how plugins run](plugins.md#how-plugins-run)). It is in this repository since it reads a theme with the same code as Glint (`glint-model`), so what it says of one is what the window shows. `Workspace::toggle_studio` opens its page beside the files (`actions::OpenStudio`; Glint's menu, `Ctrl+K`, the gallery and **Settings → Themes**), or its page in the marketplace while it isn't installed.

What Glint has for a plugin that makes themes is `looks` (`crates/glint-core/plugin-sdk/looks.js`, `crates/glint-views/src/plugins/page/looks.rs`), for one that says `"looks": true` in `may`:

- `looks.now` and `looks.wear` read the look and put one on, `looks.saved`, `save` and `forget` are about the person's own themes, and `read`, `write`, `export` and `share` about a theme as a file.
- `looks.rows` and `looks.section` are Glint's own rows on the plugin's page, the fonts and the stickers with their handles among them. An option that is added to Glint is in the Studio at once.
- `looks.picture` is Glint's window in small, in a theme that isn't on, and `looks.sign` anything that can be stuck on it.
- `looks.wheel`, `looks.fill` and `looks.readings` are what a look is made with by hand (`crates/glint-views/src/plugins/page/surface/`, and `glint_model::style::craft` for what they reckon): the wheel of colors with handles that turn together, one color of the look and the others that it goes over to, and how well everything is read on each part of the window, for eyes that don't see every color too. Glint draws and moves them itself, so what the person drags is in the look in the same frame; the plugin's code hears of it afterwards, no faster than it answers, and the page that it shows then says where the handles are. While the wheel or a color is on the page, the window shows the look itself, at none of its times of day and in no kind of place (`theme::Tried`): what is mixed is what is seen, whatever the hour.
- `looks.blocks`, `looks.specks`, `looks.day` and `looks.places` are the same for the scenery. The picture behind the window is made of blocks that are each a few steps of its program and are found in that again (`style::craft::blocks`), so a theme's file has nothing but the program. What drifts over the window has an arrow for its wind. The day is a line from midnight to midnight, and the kinds of places are chosen from; while either is on the page, the window is seen at that time and in that place (`theme::tries`), and as it is again once the page has something else.
- `looks.handles` has something to take hold of in the window itself, beside the page: the stickers, the sun of the light with an arrow as long as the light is strong, or an arrow for each kind of specks, whose tip is where their wind takes them (`surface/handles.rs`). `looks.handles("light")` has only the one, and no buttons to choose between them. What is drawn over the window is the page's overlay (`Options::overlay`), and Escape lets go of what is chosen before it closes the page.
- `looks.pad` is a pad to draw on by hand (`surface/pad.rs`, and `style::craft::pad` for the shapes): for the scene, a folder, an icon, a frame, or a drawing by any name. It has a brush, paths, shapes, pixels, an eraser and symmetry. What it can't change of a drawing that was made elsewhere is kept under what is drawn on it. What it writes is SVG as any other drawing of a theme, read by the same rules (`Drawing::read`), with a color of the theme as `@accent` and its place for a sign or its middle as `mark` and `slice`.
- `looks.point` has the person press a part of the window, and says which options belong to it.

Two more things are there for every plugin: `"beside": true` has a page stand beside the files rather than in a tab, and `ui.dropped` takes files that are dropped on it.

`crates/glint-studio` has three parts:

- **`sdk`** is a program's side of the conversation with Glint, as `plugin-sdk` is a script's: what a page is made of (`page.rs`), the asks (`looks.rs`, `files.rs`, `store.rs`), and the tools of the person's own agents (`agents.rs`). `sdk/test.rs` stands in for Glint in tests: it has a window with a theme, and presses what is on the page.
- **`making`** reckons and draws, and asks Glint for nothing: colors and what can be read (`color.rs`, `check.rs`, `moments.rs`), looks from a word, a picture or an hour (`palette.rs`, `photo.rs`, `hour.rs`), the garden, the drawings and patterns, the windows in small that agents and posters show (`poster/`), and what agents are told and can do (`agent/`).
- **`pages`** has what is shown: a file for each tab and each page over one. A page is made anew from the look after each change, and Glint finds what is different.

A look that comes from a seed is the same on every PC, and has to stay so. That is why `making` has sines, powers and rounding of its own (`math.rs`, `js.rs`), and a test refuses those of the standard library. The Studio was a script before it was a program: `making/gold` has what that script (1.7.0) made of thousands of questions, and the tests compare it bit for bit. What was added since then stands beside it (`pages/added.rs`), and a test puts itself back into that time with `options::before::go_back`.

## The gallery

`crates/glint-views/src/components/theme_gallery/` has all of the window while it is open, over the files. `Workspace::toggle_gallery` opens it (`actions::OpenThemes`; Glint's menu, `Ctrl+K`, and **Settings → Themes**).

- **Three walls** (`wall.rs`): the community's themes, ideas that `glint_model::style::make` thinks up from what is typed and chosen (`ideas.rs`), and the person's own (`yours.rs`). What hangs on any of them is a `Work` (`works.rs`). Finding, ordering and comparing the community's is `glint_model::style::Shelf`'s, which knows no window.
- **A room for each theme** (`room.rs`): the stage with the theme at its largest (`stage.rs`), and beside it what the theme changes, in the Studio's own words (`tells.rs`, `changes.rs`). Each `Part` can be left as it is now or be another theme's (`mix.rs`).
- **Trying one on** (`trial.rs`) dresses the window itself, which is used as ever over a bar that says so. `persistence::hold_look` has the look from before saved until somebody keeps another: should Glint end meanwhile, it starts with the old one.
- **What is round the themes is never in the theme that is on** (`plain.rs`), so the buttons that put one on and take it off always look the same.

**Pictures of themes** are `Miniature`s (`components/miniature/`): Glint's window, drawn by what draws the real one, in a theme that isn't on. `theme::Outfit` is such a theme with its tokens, and what is made inside `theme::wearing(&outfit, …)` is laid out and painted in it.

**A poster on the wall** (`miniature/cover.rs`) is the theme's name over the drawing it has for a head, or else over its scene. A head's drawing is far longer than a poster is wide, so the part of it that has the most to see is shown (`art/focus.rs`), out of what the narrowest head shows. A figure that is stuck on the head stands in front of the drawing's end instead (`cover/stuck.rs`), and where the name comes both turn as pale as it needs.

## The community's themes

`glint_core::themes` asks `https://shadijhade.github.io/glint-themes/index.json` for the list, and only when somebody opens the gallery. The last list is kept on the PC, so the gallery is there at once and without a connection. The list has every theme in it, so looking at one and trying it on need no other request. A theme whose drawings are large is listed without them (`partial`), and these come from `whole/` beside the list once it is looked at. **Keep it** downloads the theme's file from the repository's release, because GitHub counts those downloads; the repository's own workflow reads the counts and writes them into the list. Looking and trying count as nothing. Glint sends nothing about the person or the PC.

**Submit to the gallery** is for people who have the Theme Studio (`dialogs/submit_theme.rs`). It sends the theme's file, which has all of its drawings in it, to a server that opens a pull request with it (`glint_core::themes::offer`), so nobody needs an account at GitHub. The server is the folder `server` of the repository, and looks at a theme as the repository's workflow does. Beside the theme it gets a key that Glint made up for this and nothing else, and it writes that down nowhere. Whoever sends a theme with the same name and the same key again changes the one that waits, or proposes a new version of the one that was taken in. `ThemeMemory` keeps the key, and the number of the pull request that each theme is in.

**Share** is there without the Studio, and the dialog offers it too when the server takes nothing. It copies the theme and opens GitHub's page for a new file, `themes/<name>.json`, in the repository. The rest is a pull request in the person's own name.

To work on this without the internet, build the repository's site and point a debug build at it:

```powershell
node scripts/build.mjs --local; python -m http.server 8137 --directory dist
$env:GLINT_THEMES = "http://127.0.0.1:8137"; .\Glint.exe
```

`GLINT_THEMES_SERVER` does the same for the server that takes themes. `tests/pulls.mjs` in the repository has a GitHub for it that is made up.

## Adding an option

1. Add the choice to `style.rs` with `choice!` (or a field to an existing struct), its key to the lenient reader, and its words with `english!`. The first rule above decides whether it belongs there, and the second what its default is. Say in `style/parts.rs` which part of a theme it goes with.
2. Read it in one place in `glint-kit` (a getter in `theme.rs`, or the module that draws it). Views ask the kit.
3. Add one `Knob` to `components/style/knobs.rs`. A choice that is better seen than named gets a sample in `components/style/samples.rs`.
4. If it changes the shape of the window, draw it in the pictures of it (`components/miniature/`), so that the gallery shows it. What a theme changes is told by the same `Knob`s; a new section of them is named in `theme_gallery/changes.rs` and put on a page of Settings in `settings/pages.rs`, and what has no `Knob` (a list, numbers within limits) is told in `changes.rs` itself (`beyond_knobs`).
5. Let the theme maker use it where it suits a family (`style/make/cuts.rs`).
6. In `glint-themes`, describe it in `scripts/format.mjs` and run `node scripts/describe.mjs`, which writes the schema and the tables of `OPTIONS.md` again. With `GLINT_SOURCE` set to this folder, a test there fails while the two differ.
7. Look at it in the dark and the light theme (**Settings → Appearance → Theme switch in the title bar** has a button for that), in Arabic, in a narrow window, with a compact and a roomy density, and with a theme that has gradients and a scene.

An option can be added at any time. A word of a theme's file is never renamed or removed, because themes that people made use it.
