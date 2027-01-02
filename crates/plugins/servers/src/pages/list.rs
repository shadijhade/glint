//! The list of servers, from which all other pages are opened.

use super::browse::browse;
use super::desk::Desk;
use super::folder::{Folder, folder_on};
use super::form::form;
use super::trust::trust;
use crate::reasons::{Came, Wrong};
use crate::server::{Access, Server, Sftp, all_servers, forget, keep};
use crate::sftp::host_keys::agree_to;
use crate::sftp::settings::hosts_in_settings;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Leaf, Pick, View, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use std::cell::RefCell;
use std::rc::Rc;

/// The place in the sidebar.
///
/// # Errors
///
/// When Glint can't say which servers there are.
pub async fn servers(stay: Stay) -> Done<Option<View>> {
    let desk = Desk::of(stay);
    List::begin(&desk, say!("Servers"), browse).await?;
    Ok(desk.view())
}

/// What makes the page of a folder on a server.
type Opens = fn(&Rc<Desk>, Rc<Folder>) -> View;

/// The servers, and what the pages before one can do.
pub struct List {
    desk: Rc<Desk>,
    /// What the list is for.
    title: String,
    opens: Opens,
    suggested: Vec<Server>,
    own: RefCell<Vec<Server>>,
    /// The id of the one that is picked.
    chosen: RefCell<Option<String>>,
}

impl List {
    /// Turns to the page with the list. The `title` says what it is for, and `opens` makes that of a folder on the server.
    ///
    /// # Errors
    ///
    /// When Glint can't say which servers there are.
    pub async fn begin(desk: &Rc<Desk>, title: String, opens: Opens) -> Done {
        let suggested = hosts_in_settings().await?.into_iter().map(suggestion).collect();
        let list = Rc::new(Self {
            desk: Rc::clone(desk),
            title,
            opens,
            suggested,
            own: RefCell::new(all_servers().await?),
            chosen: RefCell::new(None),
        });
        desk.turn_to(move || list.view());
        Ok(())
    }

    /// Keeps a server without opening it, and goes back to the list.
    pub async fn keeps(&self, server: &Server, secret: &str) -> Done {
        keep(server, secret).await?;
        *self.own.borrow_mut() = all_servers().await?;
        *self.chosen.borrow_mut() = Some(server.id.clone());
        self.desk.go_home();
        Ok(())
    }

    /// Opens a server. One with a `secret` was filled in just now, and is kept once it has opened.
    pub fn enter(self: &Rc<Self>, server: Server, secret: Option<String>) -> Going<Done> {
        let list = Rc::clone(self);
        Box::pin(async move {
            let Err(wrong) = list.opens(&server, secret.as_deref()).await else {
                return Ok(());
            };
            list.desk.connections.end(&server.id);
            let (Wrong::UnknownKey(key), Access::Sftp(access)) = (&wrong, &server.access) else {
                return Err(wrong.into());
            };
            let (access, agreed) = (access.clone(), key.key.clone());
            let agree = {
                let (list, server) = (Rc::clone(&list), server.clone());
                Rc::new(move || {
                    let (list, server, secret) = (Rc::clone(&list), server.clone(), secret.clone());
                    let (access, key) = (access.clone(), agreed.clone());
                    Box::pin(async move {
                        agree_to(&access, Some(&key)).await?;
                        list.enter(server, secret).await
                    }) as _
                })
            };
            let page = trust(&list.desk, &server.name, key, agree);
            list.desk.turn_to(page);
            Ok(())
        })
    }

    async fn opens(&self, server: &Server, secret: Option<&str>) -> Came {
        if let Some(secret) = secret {
            self.desk.connections.renew(server, secret).await?;
        }
        let folder = folder_on(&self.desk, server).await?;
        if let Some(secret) = secret {
            self.keeps(server, secret).await?;
        }
        let page = (self.opens)(&self.desk, folder);
        self.desk.turn_to(move || page());
        Ok(())
    }

    async fn removes(&self, server: &Server) -> Done {
        self.desk.connections.end(&server.id);
        forget(server).await?;
        *self.own.borrow_mut() = all_servers().await?;
        self.desk.go_home();
        Ok(())
    }

    fn is_own(&self, server: &Server) -> bool {
        self.own.borrow().iter().any(|own| own.id == server.id)
    }

    /// All that there are.
    fn all(&self) -> Vec<Server> {
        let suggested = self.suggested.iter().filter(|server| !self.is_own(server));
        self.own.borrow().iter().chain(suggested).cloned().collect()
    }

    /// The one that is picked.
    fn picked(&self) -> Option<Server> {
        let chosen = self.chosen.borrow();
        self.all()
            .into_iter()
            .find(|server| Some(&server.id) == chosen.as_ref())
    }

    /// Turns to the page on which a server is changed, or a new one is added.
    fn change(self: &Rc<Self>, server: Option<Server>) -> Done {
        let page = form(&self.desk, self, server)?;
        self.desk.turn_to(page);
        Ok(())
    }

    /// Turns to the page that asks whether a server is to go.
    fn remove(self: &Rc<Self>, server: Server) {
        let list = Rc::clone(self);
        self.desk.turn_to(move || {
            let name = &server.name;
            let removes = does!([list, server] || { list.removes(&server).await });
            ui::page(
                say!("Remove “{name}”?", name = name),
                vec![
                    ui::text(say!(
                        "It goes from this list, with its password or key. On the server itself nothing changes."
                    )),
                    ui::button(say!("Remove"), removes).danger().icon("trash").into(),
                    list.desk.cancel(),
                ],
            )
        });
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let list = Rc::clone(self);
        let (all, picked) = (self.all(), self.picked());
        let is_own = picked.as_ref().is_some_and(|server| self.is_own(server));
        // The page with a button can be from before another one was picked.
        let opens = does!(
            [list] || {
                match list.picked() {
                    Some(server) => list.enter(server, None).await,
                    None => Ok(()),
                }
            }
        );
        let changes = does!(
            [list] || {
                match list.picked() {
                    Some(server) => list.change(Some(server)),
                    None => Ok(()),
                }
            }
        );
        let removes = does!(
            [list] || {
                if let Some(server) = list.picked().filter(|server| list.is_own(server)) {
                    list.remove(server);
                }
                Ok(())
            }
        );
        ui::page(
            self.title.clone(),
            vec![
                if all.is_empty() {
                    ui::text(say!(
                        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here."
                    ))
                } else {
                    self.table(all).into()
                },
                ui::button(say!("Open"), opens).main().off(picked.is_none()).into(),
                ui::button(say!("Add a server…"), does!([list] || { list.change(None) }))
                    .icon("plus")
                    .into(),
                ui::button(say!("Change…"), changes)
                    .off(picked.is_none())
                    .icon("pencil")
                    .into(),
                ui::button(say!("Remove…"), removes).off(!is_own).icon("trash").into(),
            ],
        )
    }

    fn table(self: &Rc<Self>, all: Vec<Server>) -> glint_plugin::page::ListOf<Server> {
        let list = Rc::clone(self);
        let chosen = self.picked().map(|server| server.id);
        ui::table(all)
            .column(say!("Name"), |server| server.name.clone())
            .column(say!("Kind"), |server| server.access.kind().name())
            .column(say!("Address"), Server::address)
            .group(|server| {
                if self.is_own(server) {
                    say!("Your servers")
                } else {
                    say!("In your SSH settings")
                }
            })
            .pick(Pick::One)
            .picked(|server| Some(&server.id) == chosen.as_ref())
            .on_change(does!(
                [list] | picked: Vec<Server> | {
                    *list.chosen.borrow_mut() = picked.into_iter().next().map(|server| server.id);
                    Ok(())
                }
            ))
            .on_open(does!([list] | server | { list.enter(server, None).await }))
            .entry(
                say!("Open"),
                Some("folder-open"),
                |_| true,
                does!([list] | server | { list.enter(server, None).await }),
            )
            .entry(
                say!("Change…"),
                Some("pencil"),
                |_| true,
                does!([list] | server | { list.change(Some(server)) }),
            )
            .entry(
                say!("Remove…"),
                Some("trash"),
                |server| self.is_own(server),
                does!(
                    [list] | server | {
                        list.remove(server);
                        Ok(())
                    }
                ),
            )
            .danger()
    }
}

/// A server from the person's SSH settings, which they can open without adding it.
fn suggestion(host: String) -> Server {
    Server {
        id: format!("ssh {host}"),
        name: host.clone(),
        access: Access::Sftp(Sftp {
            host,
            ..Sftp::default()
        }),
    }
}
