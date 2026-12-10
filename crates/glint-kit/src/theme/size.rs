//! Text sizes and corner radii. The text sizes are rems, so the text-size setting scales them (a rem is 14, 16 or 18
//! pixels, 16 by default); the radii are fixed pixels.

use gpui_kit::{Pixels, Rems, px, rems};

/// The smallest text (badges): 11 pixels at the default text size.
pub const XXS: Rems = rems(0.6875);
/// Small text: 12 pixels at the default text size.
pub const XS: Rems = rems(0.75);
/// 14 pixels at the default text size.
pub const SM: Rems = rems(0.875);
/// Small things inside larger ones, such as a flyout's rows.
pub const RADIUS_SM: Pixels = px(4.);
/// Buttons and fields.
pub const RADIUS: Pixels = px(6.);
/// Cards and banners.
pub const RADIUS_LG: Pixels = px(8.);
/// Dialogs.
pub const RADIUS_XL: Pixels = px(12.);
/// The sheet the files are on (its one corner, where the bar meets the rail), and what is as large on the
/// chrome or over the sheet: the address field, the dock's island.
pub const RADIUS_SHEET: Pixels = px(10.);
/// A row's or a tile's highlight (hover, selection): a rounded fill inside its line.
pub const RADIUS_ROW: Pixels = px(6.);
