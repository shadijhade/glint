//! The page on which a server is added or changed.

use super::desk::Desk;
use super::draft::Draft;
use super::list::List;
use crate::bytes::chance;
use crate::reasons::{Came, Wrong};
use crate::server::{Kind, Server};
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Field, Leaf, ui};
use glint_plugin::say;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A server that is filled in.
struct Form {
    desk: Rc<Desk>,
    list: Rc<List>,
    old: Option<Server>,
    id: String,
    draft: RefCell<Draft>,
    has_failed: Cell<bool>,
}

/// Which line of a draft something is for.
type Line = fn(&mut Draft) -> &mut String;

/// The page for a new server, or for one that is there already.
///
/// # Errors
///
/// When Windows has no random numbers.
pub fn form(desk: &Rc<Desk>, list: &Rc<List>, old: Option<Server>) -> Done<impl Fn() -> Leaf + 'static + use<>> {
    let id = match &old {
        Some(old) => old.id.clone(),
        None => new_id()?,
    };
    let form = Rc::new(Form {
        desk: Rc::clone(desk),
        list: Rc::clone(list),
        draft: RefCell::new(Draft::of(old.as_ref())),
        old,
        id,
        has_failed: Cell::new(false),
    });
    Ok(move || form.view())
}

/// An id that no other has: a UUID of version 4.
fn new_id() -> Done<String> {
    let chance = chance::<16>()?;
    let part = |from: usize, to: usize| chance.get(from..to).unwrap_or_default();
    // Two of its digits say what it is.
    let kind = match part(16, 17) {
        "0" | "4" | "8" | "c" => '8',
        "1" | "5" | "9" | "d" => '9',
        "2" | "6" | "a" | "e" => 'a',
        _ => 'b',
    };
    Ok(format!(
        "{}-{}-4{}-{kind}{}-{}",
        part(0, 8),
        part(8, 12),
        part(13, 16),
        part(17, 20),
        part(20, 32)
    ))
}

impl Form {
    /// The password that was typed, or the one that was there before when nothing was.
    async fn secret(&self) -> Came<String> {
        let draft = self.draft.borrow().clone();
        let Some(old) = self.old.as_ref().filter(|old| old.access.kind() == draft.kind) else {
            return Ok(draft.secret);
        };
        if !draft.secret.is_empty() {
            return Ok(draft.secret);
        }
        let before = old.secret().await?;
        if draft.is_for(old) {
            return Ok(before);
        }
        if !before.is_empty() && !glint_plugin::letters::trimmed(&draft.user).is_empty() {
            return Err(Wrong::said(say!(
                "Fill in the password again. The one from before was for another server"
            )));
        }
        Ok(String::new())
    }

    fn server(&self) -> Came<Server> {
        self.draft.borrow().server(&self.id)
    }

    async fn open(&self) -> Done {
        let server = self.server()?;
        self.has_failed.set(true);
        let secret = self.secret().await?;
        self.list.enter(server, Some(secret)).await
    }

    async fn keep(&self) -> Done {
        let server = self.server()?;
        let secret = self.secret().await?;
        self.list.keeps(&server, &secret).await
    }

    /// A line to fill in, which goes into the draft.
    fn line(self: &Rc<Self>, id: &str, label: String, of: Line) -> Field {
        let held = of(&mut self.draft.borrow_mut()).clone();
        let form = Rc::clone(self);
        ui::input(label, held).id(id).on_text(does!(
            [form] | text | {
                *of(&mut form.draft.borrow_mut()) = text;
                Ok(())
            }
        ))
    }

    fn secret_line(self: &Rc<Self>, label: String) -> Field {
        let form = Rc::clone(self);
        let draft = self.draft.borrow();
        let line = ui::secret(label, draft.secret.clone()).id("secret").on_text(does!(
            [form] | text | {
                form.draft.borrow_mut().secret = text;
                Ok(())
            }
        ));
        if self.old.as_ref().is_some_and(|old| draft.is_for(old)) {
            line.more("placeholder", say!("Stays as it is while this is empty"))
        } else {
            line
        }
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let form = Rc::clone(self);
        let kind = self.draft.borrow().kind;
        let kinds = Kind::ALL.map(|kind| (kind, kind.name().to_owned())).to_vec();
        let choice = ui::choices(say!("Kind"), &kind, kinds).on_change(does!(
            [form] | chosen | {
                form.draft.borrow_mut().kind = chosen;
                Ok(())
            }
        ));
        let (title, label) = match &self.old {
            Some(old) => (say!("Change “{name}”", name = &old.name), say!("Save")),
            None => (say!("Add a server"), say!("Add")),
        };
        let fields = match kind {
            Kind::Sftp => self.sftp(),
            Kind::WebDav => self.webdav(),
            Kind::S3 => self.s3(),
        };
        let name = self.line("name", say!("Name in the list"), |draft| &mut draft.name);
        // It can be out of reach just now.
        let keeps = self
            .has_failed
            .get()
            .then(|| ui::button(say!("Keep it anyway"), does!([form] || { form.keep().await })));
        ui::page(
            title,
            vec![
                choice.into(),
                Block::Many(fields),
                name.more("hint", say!("Empty: the one that it has itself")).into(),
                ui::button(label, does!([form] || { form.open().await })).main().into(),
                keeps.into(),
                self.desk.cancel(),
            ],
        )
    }

    fn sftp(self: &Rc<Self>) -> Vec<Block> {
        let form = Rc::clone(self);
        let port = self.draft.borrow().port;
        let port = ui::number(say!("Port"), port)
            .id("port")
            .min(1.0)
            .max(65_535.0)
            .more("hint", say!("Empty: 22, or as your SSH settings say"))
            .on_amount(does!(
                [form] | port | {
                    form.draft.borrow_mut().port = port;
                    Ok(())
                }
            ));
        vec![
            ui::text(say!(
                "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key."
            )),
            self.line("host", say!("Server"), |draft| &mut draft.host)
                .more("placeholder", "me@example.com")
                .into(),
            self.line("user", say!("User"), |draft| &mut draft.user)
                .more(
                    "hint",
                    say!("Empty: as your SSH settings say, or as you are called here"),
                )
                .into(),
            port.into(),
            self.line("keyFile", say!("Key file"), |draft| &mut draft.key_file)
                .more(
                    "hint",
                    say!("Empty: the keys in your folder .ssh, and those of ssh-agent"),
                )
                .into(),
            self.line("folder", say!("Folder to begin in"), |draft| &mut draft.folder)
                .more("hint", say!("Empty: your home folder"))
                .into(),
            ui::text(say!(
                "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`."
            )),
        ]
    }

    fn webdav(self: &Rc<Self>) -> Vec<Block> {
        vec![
            ui::text(say!("For Nextcloud, ownCloud, a NAS and other web servers.")),
            self.line("address", say!("Address"), |draft| &mut draft.address)
                .more("placeholder", "https://cloud.example.com/remote.php/dav/files/me/")
                .more(
                    "hint",
                    say!("Nextcloud shows it in “Files”, under its settings at the bottom left"),
                )
                .into(),
            self.warning(),
            self.line("user", say!("User"), |draft| &mut draft.user).into(),
            self.secret_line(say!("Password"))
                .more(
                    "hint",
                    say!("With a second factor, make an app password in the settings of your account there"),
                )
                .into(),
        ]
    }

    fn s3(self: &Rc<Self>) -> Vec<Block> {
        let form = Rc::clone(self);
        let (names_bucket, is_one_bucket) = {
            let draft = self.draft.borrow();
            (draft.names_bucket(), draft.is_one_bucket)
        };
        let only = names_bucket.then(|| {
            ui::switch(say!("The address is that of this bucket alone"), is_one_bucket)
                .id("isOneBucket")
                .on_switch(does!(
                    [form] | is_one_bucket | {
                        form.draft.borrow_mut().is_one_bucket = is_one_bucket;
                        Ok(())
                    }
                ))
        });
        vec![
            ui::text(say!(
                "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them."
            )),
            self.line("address", say!("Address"), |draft| &mut draft.address)
                .more("placeholder", "https://s3.eu-central-1.amazonaws.com")
                .more(
                    "hint",
                    say!("Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account"),
                )
                .into(),
            self.warning(),
            self.line("keyId", say!("Key ID"), |draft| &mut draft.key_id)
                .more("hint", say!("Empty: only what everybody may see"))
                .into(),
            self.secret_line(say!("Secret key")).into(),
            self.line("bucket", say!("Bucket"), |draft| &mut draft.bucket)
                .more("hint", say!("Empty: all that the key can list"))
                .into(),
            only.map_or(Block::Nothing, Into::into),
            self.line("region", say!("Region"), |draft| &mut draft.region)
                .more("hint", say!("Empty: the one in the address, or what the service says"))
                .into(),
        ]
    }

    fn warning(&self) -> Block {
        if !self.draft.borrow().is_open_to_all() {
            return Block::Nothing;
        }
        let warning =
            say!("With http, others in the same network can read what is sent. Use https where the server has it");
        ui::note_in(warning, "warn")
    }
}
