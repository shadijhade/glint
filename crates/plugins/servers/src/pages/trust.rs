//! The page that asks whether the key which a server shows is the right one.

use super::desk::Desk;
use crate::reasons::UnknownKey;
use glint_plugin::fault::Done;
use glint_plugin::page::{Leaf, ui};
use glint_plugin::say;
use glint_plugin::talk::Going;
use std::rc::Rc;

/// The page for the server that is called `name`. `agree` goes on once the person has agreed to its `key`.
pub fn trust(
    desk: &Rc<Desk>,
    name: &str,
    key: &UnknownKey,
    agree: Rc<dyn Fn() -> Going<Done>>,
) -> impl Fn() -> Leaf + 'static + use<> {
    let (desk, name) = (Rc::clone(desk), name.to_owned());
    let UnknownKey { key, is_changed } = key.clone();
    move || {
        let agrees = {
            let (desk, agree) = (Rc::clone(&desk), Rc::clone(&agree));
            move || {
                desk.go_back();
                agree()
            }
        };
        let (title, before, label) = if is_changed {
            let note = say!(
                "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
                name = &name
            );
            (
                say!("Is it still the right server?"),
                ui::note_in(note, "bad"),
                say!("Take the new key"),
            )
        } else {
            let text = say!(
                "This PC sees “{name}” for the first time. The key by which it proves who it is:",
                name = &name
            );
            (
                say!("Is it the right server?"),
                ui::text(ui::put(&text)),
                say!("It is the right one"),
            )
        };
        let button = ui::button(label, agrees);
        ui::page(
            title,
            vec![
                before,
                ui::code(&key, ""),
                ui::text(say!(
                    "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`"
                )),
                if is_changed { button.danger() } else { button }.into(),
                desk.cancel(),
            ],
        )
    }
}
