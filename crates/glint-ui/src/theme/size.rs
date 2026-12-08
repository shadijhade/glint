//! The type scale (Tailwind's, in rems so the text-size setting scales it: 14, 16 or 18 px per rem) and the radii
//! (fixed pixels).

use gpui_kit::{Pixels, Rems, px, rems};

/// `text-[0.6875rem]`: the smallest text (badges). 11 px at the usual size.
pub const XXS: Rems = rems(0.6875);
/// `text-xs`: 12 px at the usual size.
pub const XS: Rems = rems(0.75);
/// `text-sm`: 14 px.
pub const SM: Rems = rems(0.875);
/// `rounded-sm`.
pub const RADIUS_SM: Pixels = px(4.);
/// `rounded-md`: buttons and fields.
pub const RADIUS: Pixels = px(6.);
/// `rounded-lg`: cards and banners.
pub const RADIUS_LG: Pixels = px(8.);
/// `rounded-xl`: dialogs.
pub const RADIUS_XL: Pixels = px(12.);
/// The sheet the files are on (its one corner, where the bar meets the rail), and what is as large on the
/// chrome or over the sheet: the address field, the dock's island.
pub const RADIUS_SHEET: Pixels = px(10.);
/// A row's or a tile's highlight (hover, selection): a rounded fill inside its line.
pub const RADIUS_ROW: Pixels = px(6.);
