//! A test of the way from Settings to the plugins.

use super::tests::*;
use super::*;
use crate::dialogs::plugin::market;
use crate::testing;
use gpui_kit::TestAppContext;
use std::sync::Arc;

#[gpui_kit::test]
fn the_plugins_open_in_place_of_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    visual.update(|_, cx| market::offline::init(cx));
    go_to(&mut visual, "context-menu");
    click(&mut visual, "settings-button-plugins");
    testing::settle(&mut visual, "Settings closes", |cx| !testing::has_id(cx, "settings"));
    assert!(testing::has_id(&mut visual, "market"));
}
