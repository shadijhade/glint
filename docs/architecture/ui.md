# How Glint's interface is built

Glint's window is drawn in-process by Rust on [GPUI](https://www.gpui.rs/). There is no WebView of any kind (no WebView2, no HTML or JavaScript engine, not even for previews) and every preview is native. This page says how the window's code is put together and the rules its views keep to. It is four crates, and each names only those below it: `crates/glint-kit` (controls, theme, pictures, text and keys), `crates/glint-explorer` (tabs, listings, settings, saved state and the window's calls into Windows), `crates/glint-views` (the panes, lists, previews, Settings, dialogs and notices) and `crates/glint-ui` (start-up, the workspace that places the views, About and the updater). [CONTRIBUTING.md](../../CONTRIBUTING.md) has the short version and the checks to run; `crates/glint-ui/src/lib.rs` says in what order to read the crate.

**Speed and memory are the product.** A change that makes a hot path slower (listing, scrolling, typing, search, start-up) is wrong, even if it works.

## Rules every view keeps to

- **Use the kit, not gpui-component directly.** Views build from `crate::kit` (Button, Input, Select, Table…), which wraps gpui-component so one module absorbs its API changes. If the kit lacks something, add it to the kit; a view doesn't import `gpui_component`.
- **Theme tokens only.** No hard-coded colors or sizes: they come from `crate::theme` (light and dark, Windows' accent color).
- **Accessibility is required:**
  - Every interactive element has an accessibility role and a name: `.role(...)`, plus labels on inputs and icon-only buttons.
  - Lists and tables expose rows with names.
  - Keyboard-only use must work: focus order, Enter, Escape, the arrows.
- **Layouts stay direction-neutral, and right-to-left text works:**
  - No left/right assumptions: use the kit's start/end helpers and row direction. Arabic is written right to left, and the window mirrors itself for it (`i18n::is_rtl()`). The tests mirror layouts too (`testing::set_rtl`); look at a new view with `GLINT_LANGUAGE=ar`.
  - Never assume x grows with the text index. Use `LineLayout`'s caret functions, and `x_ranges_for_index_range` for highlights.
  - Test with an Arabic name in every text you lay out: file names, folders and documents are often Arabic or Hebrew.
- **Strings go through `t!`:** every user-visible string is `t!("English text")`, with English as the key; the catalogs in `locales/` translate it (Chinese, German, Arabic, Russian, Spanish, Polish). A table's text is `english!("…")` where it's written and `i18n::translate` where it's shown, and a count is `plural(n, "file")` with the noun written there, so `node scripts/i18n.mjs` finds every text for the translators. Never build a sentence out of translated pieces, and never compare a translated text with an English one. Look at a new view with `GLINT_LANGUAGE=qps-ploc`: what stays plain skips the catalog, and what loses its `]` gets cut off. [docs/translating.md](../translating.md) has the rest.
- **Strings handed to GPUI** are indexed by UTF-8 byte offsets on char boundaries. Lowercase names with `to_lowercase()`, not ASCII-only lowercasing. Anything that reaches disk keeps its JSON shape (`#[serde(rename_all = "camelCase")]`, `#[serde(default)]` so older files still load).
- **The UI thread never waits:**
  - File system, index service, process work and hashing go to `cx.background_spawn`, with results coming back to the entity.
  - Streams arrive through `Sink`s and update the view at most once per frame.
  - Every thread and pool, by name: [threads.md](threads.md).
- **Modal Win32 loops never run inside a GPUI callback:** the shell context menu, drag-out, and anything that pumps messages. Post a message and run it from the window subclass (`core_bridge::post_to_ui`), or on a thread of its own when the window has to go on meanwhile, as with Windows' menu beside Glint's.
- **Nor do Win32 calls that send a GPUI window messages at once:** ShowWindow, SetWindowPos, SetWindowPlacement, SetForegroundWindow, SetFocus, DestroyWindow on a GPUI window. GPUI's window procedure handles them by taking the app, which every GPUI callback and entity update already holds, so they panic. Post them with `core_bridge::post_to_ui`, or call them in a task between updates (outside `cx.update`). GetWindowPlacement and the other getters are safe.
- **Native windows:**
  - GDI-drawn preview handlers (Office) live in an owned, never-activated pop-up over the pane.
  - DirectX-drawn native views must be checked visible over GPUI first.
- **Big lists are virtualized** (`uniform_list`, `list`, `DataTable`). Nothing allocates per row per frame that could be cached. Thumbnails and icons are `RenderImage`s in an LRU, never PNG round-trips.

## Building a view

`dialogs/timeline.rs` is the reference: a whole dialog with its model, view, states, accessibility and test.

**Imports.** `use crate::kit::prelude::*; use crate::{t, theme};`. The prelude re-exports the std `test` macro on purpose: GPUI's own `test` would otherwise shadow `#[test]` once test-support is on.

**Icons:**
- The app embeds `gpui_kit::assets::AllAssets`, the full Lucide set. A missing icon draws nothing and raises no error.
- Add every `IconName` a view uses to the test list in glint-kit's `kit/tests.rs` (`every_icon_the_skeleton_draws_is_in_the_embedded_assets`).

**Accessibility:**
- `.role(..)`, `.aria_label(..)` and `.aria_description(..)` exist only after `.id(..)`.
- Icon-only buttons need `.accessibility_label(t!(..))`. Inputs take `.aria_label(..)`.
- gpui-component's Dialog host has no name: put `.role(Role::Group).aria_label(t!(title))` on the content root.

**Calling core:**
- `glint_core::host::async_runtime::spawn(glint_core::x::y(args)).await` inside `cx.spawn(async move |this, cx| ...)`. Its error is a `JoinError`: the task panicked or the runtime stopped it, said in the interface's language (what a panic said is in the crash log). For a core function that returns `Result` itself, `core_bridge::call` gives one `Result` whose error type takes the `JoinError` through `From`.
- `WeakEntity::update` returns a `Result`.
- Streams: `core_bridge::stream::<T>()` gives a `host::ipc::Channel<T>` for core plus a receiver for a GPUI task.
- Core events: `core_bridge::subscribe(cx, ...)`.

**Modal Win32 loops** start through `core_bridge::post_to_ui(job)`. Get the owner HWND with `core_bridge::hwnd_of(window)` while you have the `Window`.

**Models:**
- A dialog's data lives in a model entity with `State { Idle, Loading, Failed(msg), Ready }` and a throttled `refresh(force)`. The view observes it.
- Give the model a `Source` (a boxed async fn), so tests inject fake data and never touch the real core.

**Dialogs:**
- `dialogs::show(window, cx, t!("Title"), px(width), view)`.
- Create entities **before** opening the dialog: its builder re-runs, and entities made inside it lose their state.
- Set `.text_start()` on the content root, because the dialog layer sits outside the workspace tree.

**Right to left:**
- `row_start()` for rows whose order matters.
- `align_start`, `text_start/end` and `ps/pe/ms/me` instead of left and right.
- `pack_end()` for a row's children at its end edge. `justify_end()` is the right edge in Arabic too, even in a mirrored row.
- `back_icon()` and `forward_icon()` mirror.
- `isolate(text)` (RLI…PDI) is for display only, never in paths, inputs or aria labels.
- `rtl_line(text)` (RLE…PDF) is for a line of counts, words and units ("6 folders · 15 files · 13 MB"): in Arabic it reads from the right as one line. `isolate` is not enough there: a line that begins with a number keeps that number at the left. Display only, like `isolate`.
- A column child that should fill needs `.min_w_0()`, or long text won't wrap.
- Debug builds take `GLINT_THEME=light|dark`, so you can look at both.

**Style:**
- `let t = theme::tokens(cx).clone();` at the top of render; colors come only from `t`.
- Sizes are rems, so the text-size setting scales them: `theme::size::{XXS, XS, SM, BASE}` and `space(n)` (takes f32: `space(3.)`).
- The interface size (Settings → Appearance) is a zoom of the whole window, pixels and all: `interface_size::apply` gives it to GPUI (`Window::set_content_zoom`, [VENDOR.md](../gpui/VENDOR.md)), and from then on `window.scale_factor()` has it in it. So what goes between Windows' pixels and the window's (a screen position, a native menu, a pop-up of ours) uses `window.scale_factor()` or `interface_size::scale_at(dpi)`, never the DPI alone.
- Tinted buttons use `Button::custom(ButtonCustomVariant::new(cx)...)`.

**Keys:**
- Add a row to `actions::BINDINGS` (keys, context, action, English description) and the action to the `actions!` list.
- Contexts: Workspace, FileList, AddressFind (the search box), QuickLook, Compare.
- Never bind Ctrl+A/C/X/V/Z, Backspace, Ctrl+Backspace or Delete outside FileList (a test enforces it).
- Use `KeyBinding::load` for strings built at runtime; `KeyBinding::new` panics on bad text.
- An Escape that no view uses clears the search, else minimizes the window (`workspace/chrome/escape.rs`). So a view that closes or cancels something on Escape must stop the key, and its test says so with `testing::passes_on`.

**Tests:**
- `testing::init(cx)`, then `testing::open_window(cx, |window, cx| ...)` gives a window with the dialog layer.
- Each window crate has a `testing` module with what its layer adds, and re-exports the helpers below it. The crates above compile it through their `test-support` feature, which the app is built without.
- Hold `let _guard = testing::lock();` in every test that renders, because language and direction are process-wide. A helper must not take the lock and return a window: the guard drops when the helper returns.
- A test's saved state is held in memory, with no file: `persistence::init_with(cx, state)`.
- Real files go in a `testing::Scratch`, a folder in `%TEMP%` that is deleted when the test ends, pass or fail.
- Call `window.render_frame(cx)` before querying.
- Tests that await core poll: `cx.run_until_parked()`, check, sleep 5 ms, repeat. `testing::open_window` allows parking for core's threads.

**Windows:**
- `TitleBar::window_options()` is the base for a window with the kit title bar.
- Keep the `Subscription` that `observe_window_appearance` returns.

**Editing sources with scripts:** read and write them as UTF-8 explicitly. Python's default on Windows (cp1252) mangles the sources' non-ASCII characters.

## The window: one bar, a rail, a sheet with a dock

`workspace/` places them; a new view goes into one of them, never beside them.

- **The bar** is the title bar. It holds the address: Back, Forward, Up, and one field with where you are at its start and the search at its end. There is no toolbar row under it. Whatever sits in the bar `occlude`s, so pressing it never drags the window; the stretch after the logo has nothing in it at any width (`Workspace::bar_start`), so there is always somewhere to take hold of the window.
- **The rail** (start edge, on the chrome): the open tabs as a list, then the places. Tabs are rows, like places: every name whole. It is compact, and in the order things are reached for: Quick access as tiles, two to a line (a list with the tree's arrows from the switch at its title, or Settings → Files); the pinned folders; This PC's drives, the shares under Network, and Linux; then what finds things: the labels as one line of dots after their title, the tags as chips after theirs, the saved searches a line each. A section folds to its title (`settings.sidebar_folded`), and one with nothing in it has no title at all. On a PC as it comes, all of it is in sight without a scroll: a new section earns its lines, or folds.
  - **It is the person's to arrange.** The sections (`glint_model::sidebar::SidebarSection`) are drawn in the order of `settings.sidebar_order`, and what Glint puts there itself can be hidden (`SidebarPart`, kept in `settings.sidebar_hidden`): a new section goes into both, and a new place of Glint's own is a part. Sections and pins move by a drag (`sidebar/order.rs`), by Alt+Shift+Up and Down, and from a title's menu. All of it is arranged where it stands, in the *Edit sidebar* mode (`sidebar/edit.rs`), and not in a list in Settings that has to be matched with the sidebar.
  - **The preview can stand at its foot** (`settings.preview_place`, `Workspace::over_preview`), a card on the chrome. It has little room there, so a previewer gives what it shows all of it: its tools lie over the foot and come with the pointer (`preview/room.rs`), and the view switch, the marks and the folder's name are left to the list and to Quick Look. A new previewer with tools of its own takes a `Room` too.
  - **A row is a row, wherever it is drawn** (`sidebar/rows.rs`): `build_rows` lists rows and `lines` lays them into the list's lines (`Line::One`, `Pair`, `Dots`, `Chips`). The keyboard, a click, a drop, the menu and Hop act on a row by its place among the rows, so something drawn two to a line or as a dot gets all of them without a line of its own code. The arrows move by lines, and along a line with Left and Right; a title that folds is a stop, and Left and Right fold and open it, as a folder of the tree.
  - **Never read the list while it draws.** `self.list` (its bounds, its scroll) is read in `render` and kept in a field (`roomy`, `fade_below`): the list holds its own state while its rows are drawn, and reading it from a row panics inside the window procedure (0.16.0 closed on a scroll that way).
- **The sheet**: the files and the preview pane at its end edge. Each pane of files starts with its **head** (`components/pane_head`): the folder's picture and name in the largest type in the window, what is in it in a line ("6 folders · 15 files · 13 MB"), a chip for every kind of thing in it (pressing one puts that kind's filter in the search box; again takes it out), and under them a hairline band of the folder's make-up, told quietly (the chips carry the colors and the counts). The chips are the band's legend: a kind's chip and its part of the band light up together and are pressed alike, and the kinds with no room for a chip are in the menu of the last one ("+5"), which in a narrow pane is the only one ("8 kinds"). In a short window the head is one line. This PC and a search's results have no head: their page and the search bar are theirs. Don't put another bar between the head and the files.
- **The dock** is the sheet's last 52 px: the status bar's words at its two ends, the commands' island over its middle. What acts on the selection is in the island while there is a selection and not otherwise; nothing greyed out stands in it for long. Every button has its word, but for the pictures every file manager shares (cut, copy and paste, rename, delete, the views): a row of pictures is a riddle. Where there is no room for all the words, the rarer commands go into Tools, View and "…" first, whose rows have them, and no button loses its word before that. Its menus open upward.
- **One search.** The box looks in names and inside files, and what it finds is one list of files: a file found by its contents is a row like any other (under "Inside files"), with its matching lines under it. Don't add a second place to search from.

**A folder's row says what is in it.** In the list, the folder under the pointer and the one the keyboard is on have been read ahead (`Explorer::peeks`: the listing Enter will open with). Their rows say what they hold, in the head's words and with its band small (`file_list::Peek`, `cells::peek_cell`), at the end of the name's column: "10 files · 8.7 MB". It gives way before the name does in a narrow column.

**Light, and what lies on it.** Under everything the window draws its light (`art::aurora`, placed by `Workspace::light`): a wash of one color from the top of the window, fullest over the rail, the color of the place shown, turning when the place changes and dimming while another window is in front. It is a wash, not a lamp: quiet where it is strongest, and gone well before the foot of the window, so it ends inside the window and never at the frame or at an edge of something. That is the rule for anything like it: **a gradient that reaches an edge at strength reads as cut off by it**. Every place has a color of its own (`theme::place_tone`): Home is the accent, Documents blue, Downloads green, Pictures rose, Music orange, Videos indigo; a folder inside one is lit as it is. The same color is the place's chip in the rail, its card on This PC and its folder in a list, so where you are can be told from the corner of the eye. The sheet is a veil (`t.sheet`), thin enough that the light runs on under it unbroken; the address field and This PC's cards are glass (`t.glass`). A view on the sheet has no fill of its own, or it would be a patch on it with the light cut off at its edge; only what must hide what is under it does (`t.background`: a message over tiles, a box being typed in).

**A wallpaper takes the light's place.** When the settings show one (`glint_model::wallpaper`), the root draws `components::wallpaper::backdrop` where the light would be, and the sheet and the rail's preview card each hold a `wallpaper::pane`, which draws the picture's blurred copy under them. The theme knows a picture is behind (`theme::picture_behind`): the chrome stays clear, and `t.sheet` covers as much of the picture as the settings say (`Tokens::over_picture`). The engine (`Wallpaper`) lists the pictures chosen, reads the one whose turn it is off the UI thread, at the size the window draws it, and holds it with the copy for the panes (`wallpaper/prepare.rs`). Only the blur is made into the picture, and black and white is the GPU's. The rest is painted over it (`wallpaper/layer.rs`): washes of the chrome's color and the accent's, the fade at the edges, and grain and textures as small tiles kept as sprites (`wallpaper/textures.rs`), so most sliders cost a frame and no decoding. How much it is dimmed for the text to stay readable is worked out from the picture's own tones (`Look::dim_over`). A still picture costs a frame when it comes; an animation costs one for each of its own frames, and none while the window is in the background or Windows asks for no motion.

**Pictures: `art`, not icons, for what a row or a tile is.** A folder is `art::folder` (a known folder in its place's color with its sign on it: `art::known_folder`), a file is `art::kind` (a page in its kind's color, the kind's sign in white), a place is `art::chip`. They are drawn once at the pixels they cover and kept: a frame costs one sprite. The stroke icons (`icon(IconName::…)`) are for buttons, menus and marks beside a name, in the text's color. Don't draw a file or a folder with a stroke icon, and don't tint stroke icons to tell kinds apart. Programs and shortcuts can have an icon of their own (`file_types::has_own_icon`), which core reads from the file (`thumbs/icon.rs`) at a size icons are drawn for (`grid::icon_size`); for an app from the Store, which has no file, it asks Windows. It is never drawn larger than it is: one that is small for its tile stands on the kind's page in the place of its sign (`art::page_with`), and a shortcut to a folder is `art::folder` with the link sign. In the grid a folder is open when it has pictures in it, and the first two stand in its pocket (`art::folder_holding`). Which files those are is `glint_model::covers`'s to say and `file_grid/covers.rs`'s to keep: only the folders on screen are looked into, on core's quiet lane, and never over a network. The pictures are asked for as the tiles' own are, at their size, so a folder that is opened has its first ones at once.

### Depth: three levels, and nothing else

- **Chrome** (the bar, the rail): no fill of its own. The window is filled once (`theme::window_fill`), Mica shows through, and anything on it that needs a surface uses a see-through one (`t.accent`).
- **The sheet** (`t.sheet`): the files, the preview pane and the dock. It is part of the window, not a card lying on it: it runs to the window's end and bottom edges, and where it meets the bar and the rail it has a hairline (`t.stroke`) and its one rounded corner (`theme::size::RADIUS_SHEET`). No shadow, no gap round it. A part of the sheet has no fill of its own either; cards on it are `t.glass` with a `t.stroke` hairline.
- **Floating** (menus, the palette, dialogs, notices, the dock's island): `t.popover`, a `t.stroke` hairline, and a shadow from `theme::elevation::{raised, floating, modal}`. Never `shadow_md()` and friends: the elevations know the theme.

### States: see-through fills, the same everywhere

- Hover is `t.accent`, held down is `t.pressed`, selected is `t.selected` (`t.selected_hover` under the pointer, `t.selected_inactive` in the pane the keyboard isn't in); where you are in the rail (the tab shown, its place) is `t.current`. They are translucent, so they read on all three levels: don't mix your own with `.opacity(..)`.
- **A state is a fill, one even color, and nothing else.** No bar in the accent at the start edge of what is selected or current, no outline round it, no gradient across it: the fill says it, with the name a weight heavier where that helps (the rail). `theme::selected_fill` is that fill for rows and tiles.
- A highlight is a rounded fill *inside* its line (`theme::size::RADIUS_ROW`, a few pixels in from the edges, a pixel of air above and below), so rows selected together read as rows. The line itself is what is clicked and named. `file_list/cells.rs` is the reference.
- **The ring is the keyboard's.** The 1 px accent outline shows where the keyboard is when the selection doesn't already say (an item that isn't selected, one of several that are), and on a row of the rail only after a key was pressed (`window.last_input_was_keyboard()`): something that was clicked never gets a ring.
- **The accent is for what is chosen or on**: the selection, a toggle that is on, the main button, the ring. Meters are gray (a row's size bar is the hover's gray, the token named `t.accent`; the rail's drive bars are `capacity_bar(.., quiet: true, ..)`); a drive's own card has its bar in the accent, and red when nearly full.
- `theme::glint_fill(cx)` (the logo's pink to fuchsia, or Windows' accent to its shade) is for what is loading and nothing else (`loading_sweep`, a download's bar). Not for what is selected, not for what is current, not for decoration.

### Motion: `theme::motion`, and it is never in the way

- Hover fills fade by themselves (the vendored GPUI does it for every element with an id: see [VENDOR.md](../gpui/VENDOR.md)). Give an element that has a `.hover(..)` an id and it fades; don't animate hover by hand.
- Something that arrives is drawn through the kit's `arrives(id, element, how)`: `Arrival::fade()` where it is, `Arrival::pop()` growing its last few percent (a menu, a panel, a card; `.about(x, y)` for the corner it hangs from), `Arrival::from(x, y)` coming the last pixels to its place. `FAST` unless `.over(..)` says `BASE` or, for big surfaces, `SLOW`. It is readable from its first frame: it starts at `theme::motion::DIM` of its opacity and moves ten pixels at most. Don't write the curve out by hand.
- Something that closes fades out where it was: wrap it in the kit's `leaves(id, ..)`, inside the `deferred` or `anchored` that puts it over the window. Nothing is kept for it. The view draws what is true now, and the window's root paints what the last frame drew of it for `theme::motion::LEAVE` (`afterimages`, in the workspace's root). What is drawn under the same id in the next frame has taken its place, and then it is simply gone: a flyout that gives way to the next one. Leaving is quicker than arriving.
- A value that goes between two states and can turn back half way (the light dimming while another window is in front) is `base::transition(id, target, ..)`: it goes from wherever it is.
- Key an arrival by what arrived (`("pane-head-in", arrivals)`), so it plays once for it and not again on every redraw.
- Something with a place in a row of equal slots that is told another one (a tab when one before it closes or opens) asks the kit's `settling(id, slot, glides, ..)` how many slots off its place to paint it (`.paint_offset`): it glides there from wherever it is, and a step of more than one slot is simply made. What holds the row takes or gives up the room the same way (the tab list's height). Where the one that moves still covers a neighbour at rest, the neighbour's fill is cut there (`TabStrip::uncovered`): two fills over each other are darker than one.
- A fold's arrow is the kit's `fold_arrow(id, open, across)`: it turns between pointing to the end of the reading direction and down. Don't swap two chevrons by hand.
- **The sidebar's sections and folders unfold and fold (`Sidebar::shift_to`).** What the person has just opened or folded (`Cue`) is told from what the lines differ by. Lines put in right under its line come one after another, a sheet drawn out from under it, and the lines after them are pushed down as they come (`Shift::In`). This is the one motion that is laid out: each line that comes is as tall as is shown of it, which the list measures in every frame for the lines in view, so only as many come as the rail has room for. Lines taken out are gone at once, and the lines after them come up from where they were, painted (`Shift::Out`). Any other change of the lines is simply there.
- **The list's rows make room and close up (`file_list/settle.rs`).** When the same list has a few rows more or fewer (a file made, pasted, renamed or deleted: `settle::MOST` at most), the lines in view are painted where they were and glide to where they are laid out. A row that has just come is cut to what the rows on its place have uncovered of it, and what went is simply gone. At its end the list is scrolled back as it loses rows, and there the rows over the change come down instead. Another folder, another order, a listing or a search still coming in, and anything bigger are simply shown; so is every such change in the grid.
- A pane the person opens beside the files (the second pane, the preview pane) comes from the edge it is at (`Workspace::from_the_end`), and the files have their new width at once. The panes a window opens with are simply there, and so is a preview pane that a change of folder brings back.
- An animation never delays the thing itself: the new rows, the menu, the dialog are there and usable in the first frame.
- **A pane's view is on a stage (`crate::stage`), and it is quiet.** Into a folder: the old view grows a little about the folder's row or tile (`STEP`, six parts in a hundred) and clears as the folder's files come up; up is the same step back. Anywhere else (another tab, a search, the map) the old view gives way where it is. The old view is gone by half way and the new one comes as fast as it goes (`Flight::across`, `theme::motion::going`): two views half there are two texts on top of each other. A flight is already a frame in when it is first drawn (`theme::motion::HEAD_START`). The workspace cues it (`Workspace::cue_stages`: it sees what each pane shows change); a view never animates its own arrival. A view that shows folders says where it draws one (`spot_of(path)`, as `FileList`, `FileGrid` and `ThisPc` do) so the step is toward it. The tiles' sizes are the grid's own stage: only the tiles zoom, under a header that stays.
- **The zoom changes the layout, never the folder.** `Ctrl` and the wheel, or a pinch (`stage::Notches`), is one ladder: the list, then the grid's tile sizes from the smallest to the biggest. A view at the end of its own part asks for the next (`FileListEvent::ZoomIn`, `FileGridEvent::ZoomOut`, with the item under the pointer as the anchor) and the workspace changes the tab's view (`Workspace::zoom_view`). The tile size is the tab's own (`Explorer::zoom_grid`), so the other pane stays as it is; the one in Settings is what a tab without its own follows. Where the ladder ends the stage gives a little and comes back (`Plan::Bump`): say so with a `Limit` event, once a spin, never with a notice. Nothing a wheel or a pinch does may navigate.
- **A grid's pictures fill their row (`glint_model::grid::GridRoom::fit`).** As many tiles go across as bring the pictures nearest to the size chosen, and the pictures take the rest of the row, so the margins between them are the same at every size and width. In a narrow pane two sizes can come to the same tiles: a step of the zoom goes on to the next size that looks different (`GridRoom::zoom`, `Explorer::zoomed_size`), and a menu offers no larger tiles where there are none. While a pane is being resized the pictures it has are stretched, and sharp ones are asked for once it rests (`file_grid::picture_size`).
- **Between the list and the grid the items fly (`stage::Morph`).** The old view clears where it is (`Plan::Morph`) over the new one, which draws each item through `stage::flown` on its way from where the old view drew its picture (`picture_of(path)`) to where it is laid out. A grid that goes out of sight lets go of what it drew at once, so the workspace takes where its tiles were before that (`FileGrid::tiles`) for the list's rows to fly from. The new view is asked to show what the old one did (`arrive(anchor, morph)`): the item under the pointer stays under it. A view that joins the ladder gives both: where it draws an item's picture, and `arrive`.
- **Scale by painting, never by laying out.** `.paint_scale(..)`, `.paint_origin(..)` and `.paint_offset(..)` (the vendored GPUI: VENDOR.md) draw an element larger, smaller or moved on the GPU: the layout, and what the pointer hits, stay as they are. So they are for motion and for what answers the pointer (a tile's picture lifting: `theme::motion::LIFT`), not for sizing things: text drawn at another scale is soft until it is back at one. What something does at rest must be at a scale of one, except behind a dialog (`theme::motion::RECEDE`), where soft is what is wanted.
- Something that opens out of an item says so: `Dialog::opens_from(bounds)` (Quick Look, from `stage::spot_of`).
- Windows' "Animation effects" switch turns all of it off (`theme::motion::sync_with_windows`); so do tests. Anything animated must be right when every animation lands at once: check with the switch off.
- The wheel glides (the vendored GPUI again). Don't add your own smoothing to a scroll.

## The app's services

`startup.rs` is the only place they are wired to each other.

- **Folders, tabs, selection:** `explorer::explorer(cx)` is the `Entity<Explorer>`. Read with `.read(cx)` (`active_tab()`, `panes()`, `drives()`…), act with `.update(cx, |e, cx| e.navigate(..))`; Task-returning calls are `#[must_use]` (`.detach()` or await). Observe it to redraw; subscribe to `ExplorerEvent` for specifics. Views never keep their own copy of what the explorer holds.
- **Telling the person something** from model code: emit `ExplorerEvent::Notice` (startup.rs words it). From a view: `window.push_notification(..)`.
- **Settings:** read `state::settings(cx)`, change with `state::update` (saved soon by itself). React to a setting by observing `state::UiState`.
- **The rest of the saved state** (pinned, history, saved searches, remotes): `persistence::app(cx)` to read, `persistence::update_app(cx, |app| ..)` to change (saved soon). Observing `persistence::Persistence` hears every change.
- **Native previews:** `platform::preview_host::{show, set_rect, hide, reveal, unload}`; overlays (menus, dialogs, the palette, Quick Look) call `hide`/`reveal` while they cover the pane.
- **A preview's view** implements `components::preview::previewer::Previewer`. The frame around it (`preview::frame`, the same in the pane and in Quick Look) asks it what it can copy, select, find, page through and save, and offers that in the item's menu, the find bar and the box's keys; a view never binds those keys itself. `preview::choose` says which view a type gets, and its test's table of types (`ROUTES`) has every type Glint names: a new kind of preview is a view with the trait, a `Body` and its rows there. A Word document or a presentation is no view of its own: a worker process makes it into Markdown (`glint_core::doctext::read_markdown`) and `preview::markdown` draws that, its pictures read out of the file as they are asked for.
- **Files dropped onto a view** arrive as GPUI's own file drops (payload `ExternalPaths`), handed over by `crate::drops`: highlight with `.drag_over::<ExternalPaths>(..)`, answer what a drop at the pointer would do from `.on_drag_move::<ExternalPaths>(..)` with `drops::answer(cx, Answer::Accept(drops::into_folder(name, dest)))` when `event.bounds.contains(&event.event.position)` (each move starts refused), take the drop with `.on_drop::<ExternalPaths>(..)`, reading the dropped `ExternalPaths::paths()` and `drops::action(paths, dest, cx)` (`Some` copy, move or link in a drop, by File Explorer's rule: `platform::dragdrop::effect_for`). Do the operation through the explorer (`Explorer::drop_files(paths, dest, action, cx)`), which copies, moves or links the files as the action says (links the way Paste as link makes them) and recycles them on the Recycle Bin.
- **Dragging files out** of a view: `platform::dragdrop::start_drag_out(cx, core_bridge::MAIN, paths, Offer::Any)` once the pointer has moved past the drag threshold with the button down (`Offer::CopyOnly` for copies extracted from an archive). Spawn the future it returns and hand what it resolves to to `platform::dragdrop::finish_drag`, which reads the folder again when the items may have left it and says why a drag failed.
- **File operations** go through the explorer (`copy_to_clipboard`, `paste`, `delete_paths`, `begin_rename`/`commit_rename`, `new_item`, `undo`, `drop_files`...), never straight to glint-core from a view: the explorer offers Undo and words the result.
- **Menus**: a view emits a `ContextMenu` event with the target and a window position; from the keyboard (the menu key, Shift+F10) the position is the focused row's bottom-start corner. The workspace opens the shared menus (`components::menus::MenuHost`). The commands a person adds in Settings (`custom_commands`, whose rules are `glint_model::custom`) become rows when a menu or the palette opens (`menus::custom`). Choosing one sends what it runs on along with it, and core fills in its line and starts it off the UI thread (`glint_core::shell::run_custom_command`).
- **Taskbar progress:** `platform::window_state::taskbar_progress`.

## Keeping it fast

**Measuring during a draw:** a `canvas` (or `on_children_prepainted`) may record bounds, but never call `cx.notify` there: GPUI drops a redraw asked for during prepaint or paint, so the view would keep its first, unmeasured layout (the picture preview drew nothing until this was found). Ask after the frame instead: `window.on_next_frame(move |_, cx| cx.notify(id))`.

**A view that is not on screen does nothing.** Every pane has its list, grid, columns view, months strip and head from the start, whichever of them it shows, and they all follow the explorer. One that reads, lists or keeps something whenever the explorer changes does that for every folder opened while it is hidden: the columns view listed every focused folder again in each pane and freed its 100,000 entries on the UI thread (12 ms a pane, in the middle of showing the next folder); the Gallery's months were worked out for every folder. In an observer or a subscriber, check first that the pane shows your view, and let go of what you kept when it stops (`ColumnsView::rest`).

**A big listing is let go of with `explorer::let_go`.** An entry owns four strings and whoever holds a listing last frees them all. A model or a view that replaces a listing it holds hands the old one to `let_go`, which frees it on a background thread a moment later.

**Don't draw a frame that only says "wait".** A window at rest draws the moment something changes (VENDOR.md, early frames), so a change announced just before its result arrives costs the result a frame. A folder says it is loading only if it takes 40 ms (`LOADING_SAID_AFTER` in `explorer/nav.rs`); a selection that is the one already there tells nobody (`apply_selection`). Do the same in new code: tell the views once, when there is something to show.

**A re-read never overtakes a navigation.** A tab's newest navigation wins (`nav_seq`), and reading its folder again is a navigation too: one that began while the tab was on its way to another folder took the tab back, and the folder asked for never opened (Enter on a folder did nothing about one time in four in an end-to-end check, where a change notice arrived in that moment). `Explorer::reload` waits while `Tab::loading` is set and is done afterwards only if the tab still shows the folder. Reading a folder ahead can bring such a notice itself. A change inside a subfolder is not reported to the folder above when it happens: NTFS brings the subfolder's row there up to date, and reports the subfolder as modified, the next time anyone opens it (a listing, a `metadata` call). So the first time a folder is read ahead after something changed in it, the folder above may be read again 200 ms later, rightly (the row's date is new); opening it again reports nothing, and nor does a last-access date. Measured in the app: the pointer resting on eight such folders three times over re-read the folder shown once. To re-read a tab's folder, call `reload` (or `reload_folder`); don't call `navigate` with the tab's own path.

**Speed is measured in the real app.** `GLINT_FRAME_LOG=1` prints to stderr, among every frame's cost: `input kind=… at=…` for every press, `nav read`, `nav applied`, `nav told` and `nav shown` for a folder on its way from the press to the screen, `rows built`, and `span name=… ms=…` for any timed step that took a quarter of a millisecond or more. `GLINT_FRAME_STATS=<file>` prints nothing: it keeps the same numbers in memory, the steps shorter than that too and the time from an input to the frame that answers it, and writes their medians, percentiles and counts to the file when Glint ends. Time a render or a handler you suspect with `let _span = crate::perf::span("name");` at its top (nothing is read, printed or kept when neither is set). `GLINT_BENCH_START=<file>` writes the time from the moment Windows made the process to the first folder painted, and every mark on the way (`glint_core::startup::mark`).

Measure with the build made for it, optimized as a release and behaving as a development copy:

```powershell
cargo build --profile profiling --locked -p glint
npm run bench -- --start --ui
```

`--start` launches it ten times, and `--ui` drives its window over a folder of 100,000 files (`glint-ui`'s `selftest/bench.rs`), both on a profile of their own; each measure is compared with the last run that took it on the same folder (`scripts/bench.mjs` says the rest). Compare the frames' `draw` (`layout`, `prepaint` and `paint` are its parts) and count them too: a change that draws half as many is worth more than one that draws each a little faster. What keeps the window from answering between two frames is in `ui thread late`, how long something that was due waited for that thread. How many frames are drawn, and how long an input waits for its frame, depends on the display, whose `refresh` the run notes first. The memory numbers are the process's own after each part of the run. Run it three times before the change: the first reads the files from the disk, and searches them for longer, which the others find in Windows' cache. How far those two are apart is noise, and so is a change smaller than that.

**Where the time goes inside a step** is read from a recording of the processor. Windows has the recorder (`wpr`, from a terminal run as administrator); the analyzer, WPA, is the Windows Performance Toolkit of the Windows ADK. Start Glint, and then around the thing to look at, kept to a few seconds (the recording is in memory):

```powershell
wpr -start CPU
wpr -stop "$env:TEMP\glint.etl"
```

Open the `.etl` in WPA, add the folder of `Glint.pdb` (beside the measured `Glint.exe`) under **Trace → Configure Symbol Paths** and load the symbols. **CPU Usage (Sampled)** by process, thread and stack says what ran, with the line of every function; **CPU Usage (Precise)** says what the UI thread waited for.

## What Glint knows, and what it puts forward (`crate::aware`)

The menus and the dock say true things about what the pointer is on.

- **Only what is known is said.** Every fact is an `Option` (`glint_model::aware::Probed`), and unknown draws nothing: no spinner, no dots, no guess.
- **Finding out happens before it is needed, and never on the UI thread.** `Aware::look_ahead` (the row the pointer rests on, the selection once it settles) asks the engine's quiet lane (`glint_core::aware`: threads in Windows' efficiency mode, at background priority); `Aware::look_now` is for what is on screen. Ask through the entity, never the engine: it keeps the answers for each version of a file, stops what is no longer wanted, and tells its observers at most once a frame. Nothing is asked about a cloud file that isn't on the disk, about a network or a removable drive, or about more than 200 items.
- **A menu's rows never move once it is on screen.** What is found out later changes the head only, whose height is fixed (`MenuView::set_head`).
- **A greyed row says why** (`Entry::disabled_because`): its tooltip, and what a screen reader adds.
- **Its animations end.** The glint's ring turns once (`viz::glint_ring`), a number rolls to its value and rests (`viz::roll`): a window at rest draws nothing.
- **A menu is as wide as its rows need** (`menus/view/fit.rs`): 264 px at least at the default text size (a flyout 176), and more only for a row that is longer. The width is worked out once, when the menu is first drawn, so facts and badges that come late, what is typed and a flyout leave it as it is. The head has the room that the rows leave it: facts are left out from the end on (one that came late stays), badges are cut or counted ("+2"), and a tooltip has all of them. A name in a row's words is shortened in the middle, and `Entry::in_full` has it whole for the tooltip, the filter and a screen reader. `draw` takes its paddings from `fit`: one that is changed only where it is drawn cuts the longest row.
- **Windows' own menu is a flyout that Windows draws** (`menus/view/side.rs`, `menus/windows.rs`, `glint_core::shellmenu::SideMenu`). To the rows, the pointer and the keyboard it is one more column. It is read, shown and run on a thread of its own ([threads.md](threads.md)), as reading it loads what every app adds to it and the call that shows it returns only once it has closed. That thread's windows aren't in front: Glint's window keeps the keyboard, its clicks and the pointer's moves over it, hands the menu its keys, and closes it when the pointer is on another row. An extension that hangs holds up that thread alone. The menu is given up after ten seconds, and the next one gets another thread. Like the tray icon's menu it is dark or light with the theme (`glint_win::menu::set_dark`).
- **A menu for one item waits a breath for what is being found out.** `MenuHost::open_list_menu` asks at once (`look_now`) and opens 40 ms later (`LOOK_FIRST`) when something about the item is still unknown, so its head and rows are decided once, with the facts; an item already known opens in the same frame. A second look at what a lane is already finding out leaves its run alone (`Aware::look`).
- **The dock folds, it is never cut.** Beside the island each end is told its room (`Wide::beside`): the selection's words go from one line to two short ones (what is selected, then what is known of it), then end in an ellipsis, then go; the chip and the work line go from their words to fewer words to their picture alone. A new piece of the dock says what it does at each of those widths, and a test holds it (`status_bar/tests_aware.rs`).
- **The island uses the first of its folds that fits** (`command_bar::Fold`, from every button with its word to the edits in one menu). What a fold needs is not guessed from the length of its words: its buttons are laid out off screen (`CommandBar::need`), only for the folds that are asked about, and again only when the buttons, the language, the text size or the screen's scale change (`CommandBar::signature`). So the right fold is drawn from the first frame, in every language.
- **What a menu opens over builds its tooltip with `menus::tooltip_under`** (the list's cells, the grid's tiles, the columns' rows): GPUI asks for a tooltip half a second after the pointer came to rest, the pointer rests where the right-click was, and the row's name would open over the menu.

## Marks: a label, tags and a comment (`glint_model::marks`, `glint_core::marks`)

[docs/marks.md](../marks.md) says what a person and a script can rely on. Code that touches marks keeps to these:

- **The file is the home.** Where the drive keeps named streams, a mark is in the file's own stream (`glint.label`, `glint.tags`, `glint.comment`) and nowhere else. Beside the file (`.glint-marks`) and the ledger on this PC are for drives and items that can't hold a stream, and writing to one home takes the item out of the homes after it (`marks::home_of`). Ask the volume (`caps::has_streams`), never an error's text.
- **Marks are plain text in every home.** UTF-8 a person can read and a script can write: `Get-Content f -Stream glint.comment`. No database and no binary format outside the index's own snapshot.
- **Marking never changes a file's dates or contents.** A stream is written under `tags::keep_times`; a mark beside a file or in the ledger touches only that file.
- **Only what is known is drawn.** A row whose marks aren't read yet draws none: no placeholder, no guess.
- **A listing costs what it cost before.** No mark is read to list a folder. Rows on screen are read in batches off the UI thread (`RowFacts`); every row of a folder is read only when a marks column sorts, groups or filters (`ask_all`), and a view never reads marks itself.
- **Every change goes through `dialogs::tags::set_marks`** (or core's `marks_set` and `marks_put`, `set_many` where there is no runtime), so it is one Undo step with its words and `TagsChanged` tells the views. An import and a paste included.
- **XYplorer's files are only read.** Never written, moved or held open (`xy_find::read_shared` shares for writing); Glint writes its own exports, never `tag.dat`.
- **What 0.16 wrote keeps working.** `glint.tags` keeps its name and format, and a key, a stream name or a file's line format is never renamed. A 0.16 app or service that meets a 0.17 file still sees its tags.
- **No new crate for marks.**
- **What comes from outside is data.** A `.glint-marks` from a USB stick, a `tag.dat`, an import and an export are read capped (4 MB and 100,000 lines; 64 MB), a name with `\`, `/` or `..` in a sidecar is refused (it can only speak of its own folder), nothing in them is run and none of it panics.
- **A label is not a state.** Selection, hover and drop keep their one fill; a label is drawn under them, through `theme::label_wash`, and never in the accent. A selected row shows its selection alone.
- **The marks filter is one.** `glint_query::MarksFilter` serves the service and the window, where `glint_model::marks::Wanted` wraps it. glint-query has no Windows code and two small dependencies, so the SYSTEM service still keeps few. `tests/fixtures/marks-filter.txt` holds its cases, and a change to the filter is a change to that table. The lists of filter keys the interface keeps read `marks::KEYS`.
- **The service never sends a comment's text.** It says which files match; the app reads the comment from the file with the person's own rights. A far read (a stream that left the record) opens by file reference and reads only the three `glint.*` streams.
