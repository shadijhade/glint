//! "Folder icon": how one folder looks, to find it among many. Glint draws it an icon in a color and with a sign, or it gets
//! one from a file. The folder keeps it as File Explorer has it (`glint_core::thumbs::folder_icon`), which shows it too.

use super::hint;
use crate::components::icon_choice::{self, Signs};
use crate::components::settings::labels::{PALETTE, color_name};
use crate::components::settings::widgets;
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::platform::pickers;
use crate::{art, core_bridge, dialogs, t, theme};
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::thumbs::folder_icon::{self, Change, Drawn, Error, Folder, Place};
use glint_model::paths::{base_name, into_text};
use gpui_kit::rgb;
use std::path::{Path, PathBuf};

/// How wide the dialog is.
const WIDTH: Pixels = px(456.);

/// The signs that are offered while nobody looks for another: what people keep in folders.
const SIGNS: [IconName; 47] = [
    IconName::Star,
    IconName::Heart,
    IconName::House,
    IconName::Briefcase,
    IconName::GraduationCap,
    IconName::BookOpen,
    IconName::FileText,
    IconName::Image,
    IconName::Camera,
    IconName::Clapperboard,
    IconName::Music,
    IconName::Headphones,
    IconName::Mic,
    IconName::Gamepad2,
    IconName::Code,
    IconName::Terminal,
    IconName::Database,
    IconName::Globe,
    IconName::Cloud,
    IconName::Download,
    IconName::Archive,
    IconName::Lock,
    IconName::Key,
    IconName::Wallet,
    IconName::ShoppingCart,
    IconName::Users,
    IconName::Baby,
    IconName::PawPrint,
    IconName::Plane,
    IconName::Car,
    IconName::MapPin,
    IconName::Coffee,
    IconName::Utensils,
    IconName::Dumbbell,
    IconName::Palette,
    IconName::Wrench,
    IconName::FlaskConical,
    IconName::Lightbulb,
    IconName::Rocket,
    IconName::Trophy,
    IconName::Flag,
    IconName::Calendar,
    IconName::Flame,
    IconName::Leaf,
    IconName::Sun,
    IconName::Gift,
    IconName::Bookmark,
];

/// How many rows they take in the dialog.
const ROWS: f32 = 4.;

/// What is told once a folder's icon was changed, or couldn't be.
type Then = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// Asks how the folder at `path` is to look, in a dialog of `window`. `then` is told once it looks another way.
pub fn open(path: PathBuf, window: &mut Window, cx: &mut App, then: impl Fn(&mut Window, &mut App) + 'static) {
    let view = cx.new(|cx| FolderIcon::new(path, std::rc::Rc::new(then), window, cx));
    let shown = view.clone();
    // For translators: the title of a dialog in which a folder is given an icon of its own.
    dialogs::show_unless(window, cx, t!("Folder icon"), WIDTH, view, move |cx| {
        shown.read(cx).is_changing
    });
}

/// Has `how` change the icon of the folder at `path` off the UI thread. Ctrl+Z in the main window takes it back. Says why
/// where it couldn't, and tells `then` whether it could.
pub(crate) fn change(
    path: PathBuf,
    how: impl FnOnce(&Path) -> Result<Option<Change>, Error> + Send + 'static,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let changed = spawn_blocking(move || how(&path));
    window
        .spawn(cx, async move |cx| {
            let Ok(changed) = changed.await else { return };
            cx.update(|window, cx| {
                let could = changed.is_ok();
                match changed {
                    Ok(change) => {
                        if let Some((change, explorer)) = change.zip(try_explorer(cx)) {
                            explorer.update(cx, |explorer, cx| explorer.remember_icon(change, cx));
                        }
                    }
                    Err(reason) => {
                        // For translators: the title of a notice, when a folder couldn't be given another icon.
                        let failed = Notification::error(reason.to_string()).title(t!("Couldn't change the icon"));
                        window.push_notification(failed, cx);
                    }
                }
                then(could, window, cx);
            })
            .ok();
        })
        .detach();
}

/// The dialog.
struct FolderIcon {
    path: PathBuf,
    /// What is known of the folder, once it was looked at.
    folder: Option<Folder>,
    /// Whether that was done, and the folder can't be given an icon.
    is_refused: bool,
    /// The color, by its place among all.
    color: usize,
    sign: Option<IconName>,
    /// Whether the person has chosen a color or a sign. Until then they are those that the folder has.
    is_chosen: bool,
    signs: Signs,
    /// Whether the folder is being changed.
    is_changing: bool,
    then: Then,
}

impl FolderIcon {
    fn new(path: PathBuf, then: Then, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let looked = {
            let path = path.clone();
            spawn_blocking(move || folder_icon::of(&path))
        };
        cx.spawn(async move |this, cx| {
            let folder = looked.await.ok().flatten();
            this.update(cx, |this, cx| {
                this.knows(folder);
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            path,
            folder: None,
            is_refused: false,
            // Blue, which no plain folder is.
            color: PALETTE
                .iter()
                .position(|color| *color == 0x003b_82f6)
                .unwrap_or_default(),
            sign: SIGNS.first().copied(),
            is_chosen: false,
            signs: Signs::new("folder-icon", &SIGNS, true, window, cx),
            is_changing: false,
            then,
        }
    }

    /// The folder was looked at. What it has is what the choice begins with.
    fn knows(&mut self, folder: Option<Folder>) {
        let drawn = folder.as_ref().and_then(Folder::drawn);
        if let Some(drawn) = drawn.filter(|_| !self.is_chosen) {
            self.color = PALETTE
                .iter()
                .position(|color| *color == drawn.color)
                .unwrap_or(self.color);
            self.sign = drawn.sign.as_deref().and_then(art::sign_named);
        }
        self.is_refused = folder.is_none();
        self.folder = folder;
    }

    /// The icon as it is chosen.
    fn drawn(&self) -> Drawn {
        Drawn {
            color: PALETTE.get(self.color).copied().unwrap_or(PALETTE[0]),
            sign: self.sign.map(|sign| art::name_of_sign(sign).to_string()),
        }
    }

    /// The icon that the folder has now.
    fn now(&self) -> Option<&Place> {
        self.folder.as_ref()?.icon.as_ref()
    }

    /// Whether the folder can have an icon, and another one than it has would come of the choice.
    fn can_save(&self) -> bool {
        let folder = self.folder.as_ref();
        !self.is_changing && folder.is_some_and(|folder| folder.drawn() != Some(self.drawn()))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save() {
            return;
        }
        let drawn = self.drawn();
        let pictures = art::folder_icon_pictures(rgb(drawn.color).into(), self.sign, cx);
        self.change(
            move |folder| folder_icon::draw(folder, &drawn, &pictures().unwrap_or_default()),
            window,
            cx,
        );
    }

    /// Has `how` change the folder's icon, and closes the dialog once it has.
    fn change(
        &mut self,
        how: impl FnOnce(&Path) -> Result<Option<Change>, Error> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_changing = true;
        cx.notify();
        let (this, then) = (cx.weak_entity(), self.then.clone());
        change(self.path.clone(), how, window, cx, move |could, window, cx| {
            this.update(cx, |this, cx| {
                this.is_changing = false;
                cx.notify();
            })
            .ok();
            if could {
                dialogs::close(this.entity_id(), window, cx);
                then(window, cx);
            }
        });
    }

    /// Has the person choose an icon that is in a file, in Windows' own window for it.
    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One in the folder is named from there.
        let now = self.now().map(|icon| Place {
            file: self.path.join(&icon.file),
            index: icon.index,
        });
        // Where File Explorer's window begins too, with its folder marked.
        let first = || Place {
            file: r"%SystemRoot%\System32\shell32.dll".into(),
            index: 3,
        };
        let chosen = pickers::icon(core_bridge::hwnd_of(window), now.unwrap_or_else(first));
        cx.spawn_in(window, async move |this, cx| {
            if let Some(icon) = pickers::chosen(chosen, cx).await {
                this.update_in(cx, |this, window, cx| {
                    this.change(move |folder| folder_icon::give(folder, Some(&icon)), window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// The folder as it will look: large, and as it is in a list.
    fn preview(&self, t: &theme::Tokens, cx: &App) -> Div {
        let color = rgb(self.drawn().color).into();
        let rem = theme::rem_size(cx);
        let look = |side: f32| art::folder_icon(space(side).to_pixels(rem), color, self.sign, cx);
        let name = into_text(&self.path);
        let name = isolate(base_name(&name).to_owned());
        let in_a_list = align_row(2.)
            .px(space(2.))
            .py(space(1.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .child(look(5.))
            .child(div().min_w_0().truncate().child(name));
        row_start()
            .items_center()
            .gap(space(5.))
            .child(look(20.))
            .child(div().flex_1().min_w_0().child(in_a_list))
    }
}

impl Render for FolderIcon {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let can_save = self.can_save();
        dialogs::main_action(cx, can_save, Self::save);
        let can_be_changed = !self.is_changing && self.folder.is_some();
        let colors = PALETTE.map(|color| (color_name(color), Background::from(rgb(color))));
        let colors = icon_choice::colors(
            "folder-icon",
            colors,
            Some(self.color),
            |this: &mut Self, nth, _| (this.color, this.is_chosen) = (nth, true),
            &t,
            cx,
        );
        let signs = self.signs.to_choose(
            self.sign,
            ROWS,
            |this: &mut Self, sign, _| (this.sign, this.is_chosen) = (sign, true),
            &t,
            cx,
        );
        let about = if self.is_refused {
            let why = t!("This folder can't have an icon of its own.");
            widgets::refusal(&["folder-icon-refused"], why, &t)
        } else {
            // For translators: under the choice of a folder's icon.
            let more = t!("File Explorer shows it too. It goes along when the folder is moved or copied.");
            hint(more, &t).into_any_element()
        };
        let from_a_file = Button::new("folder-icon-file")
            .outline()
            // For translators: a button that opens Windows' own window, to choose an icon that is in a file.
            .label(t!("From a file…"))
            .disabled(!can_be_changed)
            .on_click(cx.listener(|this, _, window, cx| this.choose_file(window, cx)));
        let remove = Button::new("folder-icon-remove")
            .outline()
            .label(t!("Remove icon"))
            .disabled(!can_be_changed || self.now().is_none())
            .on_click(cx.listener(|this, _, window, cx| {
                this.change(|folder| folder_icon::give(folder, None), window, cx);
            }));
        let save = Button::new("folder-icon-save")
            .primary()
            .label(t!("Save"))
            .loading(self.is_changing)
            .disabled(!can_save)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        // As far down as `last_line` has its own.
        let others = align_row(2.).flex_1().pt(space(1.)).child(from_a_file).child(remove);
        let last = dialogs::last_line([dialogs::cancel_button("folder-icon-cancel"), save]);
        col()
            .id("folder-icon")
            .role(Role::Group)
            .aria_label(t!("Folder icon"))
            .test_support()
            .gap(space(4.))
            .pt(space(2.))
            .text_start()
            .text_size(theme::size::SM)
            .child(self.preview(&t, cx))
            .child(colors)
            .child(row_start().child(self.signs.search(&t)))
            .child(signs)
            .child(about)
            .child(row_start().gap(space(2.)).child(others).child(last))
    }
}

#[cfg(test)]
mod tests;
