//! Which view has the preview. There is one for all of them, and the newest to ask has it.

use super::Logical;
use std::sync::atomic::{AtomicU64, Ordering};

/// A preview as the view that asked for it knows it. What the view asks of it counts until another view has it, so a
/// view that goes late can't move, hide or end the one that took its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token(u64);

impl Token {
    /// A token no other preview has.
    #[must_use]
    pub fn next() -> Self {
        // Process-wide, so that no two are the same.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What the view that has the preview wants of it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Claim {
    token: Token,
    /// Where the preview goes, once the view has a place for it.
    pub(super) rect: Option<Logical>,
    /// Something covers that place, such as a menu.
    pub(super) covered: bool,
}

/// The claim of the view that has the preview, while there is one.
#[derive(Debug)]
pub(super) struct Claims(Option<Claim>);

impl Claims {
    /// No view has the preview.
    pub(super) const fn new() -> Self {
        Self(None)
    }

    /// Gives the preview to a view that has `rect` for it, whoever had it before.
    pub(super) fn take(&mut self, rect: Option<Logical>) -> Token {
        let token = Token::next();
        self.0 = Some(Claim {
            token,
            rect,
            covered: false,
        });
        token
    }

    /// The claim of `token`'s view, while that view has the preview.
    pub(super) fn get(&self, token: Token) -> Option<&Claim> {
        self.0.as_ref().filter(|claim| claim.token == token)
    }

    /// Puts the preview at `rect`. False when that changes nothing, as for a view that no longer has it.
    pub(super) fn place(&mut self, token: Token, rect: Logical) -> bool {
        self.change(token, |claim| claim.rect.replace(rect) != Some(rect))
    }

    /// Says whether something covers the preview's place. False when that changes nothing, as for a view that no longer
    /// has it.
    pub(super) fn cover(&mut self, token: Token, covered: bool) -> bool {
        self.change(token, |claim| std::mem::replace(&mut claim.covered, covered) != covered)
    }

    /// Takes the preview from `token`'s view, unless another has it.
    pub(super) fn give_up(&mut self, token: Token) {
        self.0.take_if(|claim| claim.token == token);
    }

    fn change(&mut self, token: Token, change: impl FnOnce(&mut Claim) -> bool) -> bool {
        self.0.as_mut().filter(|claim| claim.token == token).is_some_and(change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Logical = Logical {
        x: 10.0,
        y: 20.0,
        width: 300.0,
        height: 200.0,
    };

    #[test]
    fn a_view_places_and_covers_the_preview_it_has() {
        let mut claims = Claims::new();
        let view = claims.take(None);
        assert!(claims.place(view, BOX));
        assert!(!claims.place(view, BOX), "it is there already");
        assert!(claims.cover(view, true));
        assert!(!claims.cover(view, true), "it is covered already");
        let claim = claims.get(view).expect("the view has the preview");
        assert_eq!((claim.rect, claim.covered), (Some(BOX), true));
    }

    /// GPUI keeps the views of the frame before for a while, so an old one can go after a new one has come, and both
    /// may be the pane's.
    #[test]
    fn a_view_that_goes_after_another_took_the_preview_leaves_it_alone() {
        let mut claims = Claims::new();
        let before = claims.take(Some(BOX));
        let now = claims.take(Some(BOX));
        assert!(claims.get(before).is_none());
        assert!(!claims.cover(before, true));
        assert!(!claims.place(before, Logical { x: 0.0, ..BOX }));
        claims.give_up(before);
        let claim = claims.get(now).expect("the newer view still has the preview");
        assert_eq!((claim.rect, claim.covered), (Some(BOX), false));

        claims.give_up(now);
        assert!(claims.get(now).is_none());
    }
}
