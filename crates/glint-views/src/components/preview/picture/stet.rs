//! stet, the optional tool that draws EPS files: the offer to install it, where there is nothing to show of one without
//! it, and what follows once it is here.

use super::{KEPT, KeptPictures, PictureView};
use crate::components::file_grid::thumbnail;
use crate::components::settings::tools::{Tools, installer, needed};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::t;
use glint_core::postscript::TOOL;
use glint_model::file_types::is_postscript;

/// What the view of an EPS file has to do with stet.
#[derive(Default)]
pub(super) struct Stet {
    /// What installs it, once there was nothing to show without it.
    tools: Option<Entity<Tools>>,
    /// Tells how far that is.
    progress: Keep<Subscription>,
    /// Tells that it was installed.
    came: Keep<Subscription>,
}

/// stet was installed. It is set anew each time, which is what its observers hear.
pub(crate) struct Came;

impl Global for Came {}

/// stet was installed, so EPS files are read again: those on screen now, and the others when they are shown next.
pub(crate) fn came(cx: &mut App) {
    KEPT.with_borrow_mut(KeptPictures::clear);
    thumbnail::ask_for_undrawn(cx);
    cx.set_global(Came);
}

impl PictureView {
    /// Reads an EPS file again each time stet is installed.
    pub(super) fn wait_for_stet(&mut self, window: &Window, cx: &mut Context<Self>) {
        if is_postscript(&self.entry) {
            let came = cx.observe_global_in::<Came>(window, |this, window, cx| this.again(window, cx));
            self.stet.came.hold(came);
        }
    }

    /// Offers to install stet from now on.
    pub(super) fn offer_stet(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.sources.tools.clone() else {
            return;
        };
        let tools = installer(TOOL, backend, cx);
        self.stet.progress.hold(cx.observe(&tools, |_, _, cx| cx.notify()));
        self.stet.tools = Some(tools);
    }

    /// The card that offers it, until it is here.
    pub(super) fn stet_offer(&self, cx: &App) -> Option<Div> {
        let card = needed(
            self.stet.tools.as_ref()?,
            TOOL,
            t!(
                "stet draws EPS files like this one: a 16 MB program from its GitHub release, checked before it's used."
            ),
            IconName::Image,
            cx,
        )?;
        // It fills the width it is given, which the middle of the pane gives to none: no more than the message above has.
        Some(div().w_full().max_w(rems(24.)).child(card))
    }
}
