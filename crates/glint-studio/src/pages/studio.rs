//! The studio itself: its tabs, the buttons below them, and what takes the place of a tab for a while.

use crate::sdk::fault::Done;
use crate::sdk::looks;
use crate::sdk::page::{View, ui};
use crate::sdk::serve::Stay;
use crate::t;
use serde_json::Value as Json;
use std::rc::Rc;

/// The page of the studio. So far it says which theme the window wears.
pub async fn studio(_given: Stay) -> Done<Option<View>> {
    let now = looks::now().await?;
    let name = now
        .pointer("/theme/name")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let view: View = Rc::new(move || ui::page(t!("Theme Studio"), vec![ui::plain(&name)]));
    Ok(Some(view))
}

#[cfg(test)]
mod tests {
    use crate::sdk::test::Glint;
    use serde_json::json;

    #[test]
    fn the_studio_opens_with_the_theme_that_the_window_wears() {
        let glint = Glint::start(crate::plugin());
        glint.answers(|method, _, _| match method {
            "look.now" => Some(Ok((
                json!({"theme": {"name": "Dusk *by the sea*"}, "isDark": true}),
                Vec::new(),
            ))),
            _ => None,
        });
        let page = glint.place("studio");
        assert_eq!(glint.page(page)["title"], "Theme Studio");
        assert_eq!(glint.texts(page), ["Dusk \\*by the sea\\*"]);
        assert_eq!(glint.answered.borrow().get(&page), Some(&Ok(json!(null))));
        let closed = glint.call("closed", json!({"page": page}));
        assert_eq!(glint.answered.borrow().get(&closed), Some(&Ok(json!(null))));
        assert!(glint.logged.borrow().is_empty());
    }
}
