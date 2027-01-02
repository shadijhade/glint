//! Opens servers, and keeps the connections to those that were used last, for as long as the page is there.

use crate::dav::Dav;
use crate::parallel::{Behind, stoppable};
use crate::reasons::{Came, Wrong};
use crate::remote::Remote;
use crate::s3::Buckets;
use crate::server::{Access, Server};
use crate::sftp::files::Files;
use crate::sftp::session::Session;
use crate::sftp::ssh::session_to;
use glint_plugin::net::servers;
use glint_plugin::run;
use glint_plugin::say;
use glint_plugin::url::Url;
use std::cell::RefCell;
use std::rc::Rc;

/// How many servers stay connected. Each `ssh` is a program, and Glint runs only a few at once for one plugin.
const MOST: usize = 2;

/// A server that is connected.
struct Opened {
    id: String,
    remote: Remote,
    /// The conversation with it. For the others each request is a connection of its own, so there is none to lose.
    session: Option<Rc<Session>>,
}

impl Opened {
    fn is_open(&self) -> bool {
        self.session.as_ref().is_none_or(|session| session.is_open())
    }

    fn close(&self) {
        if let Some(session) = &self.session {
            session.close();
        }
    }
}

/// The connections of a page.
pub struct Connections {
    /// Whatever has to be tidied up on a server is done behind the page.
    behind: Behind,
    /// What is open. The one that was used last comes last.
    all: RefCell<Vec<Rc<Opened>>>,
}

impl Connections {
    /// None yet, of a page that has this behind it.
    #[must_use]
    pub fn of_page(behind: Behind) -> Self {
        Self {
            behind,
            all: RefCell::default(),
        }
    }

    /// A server, for what the person waits for. A connection that has broken off is made anew.
    ///
    /// # Errors
    ///
    /// When the server can't be reached, or the person doesn't let the plugin reach it.
    pub async fn to(&self, server: &Server) -> Came<Remote> {
        let known = self.all.borrow().iter().find(|opened| opened.id == server.id).cloned();
        let opened = match known.filter(|opened| opened.is_open()) {
            Some(opened) => opened,
            None => self.begin(server, &server.secret().await?).await?,
        };
        {
            let mut all = self.all.borrow_mut();
            all.retain(|other| !Rc::ptr_eq(other, &opened));
            all.push(Rc::clone(&opened));
        }
        // What was cut off is taken away first. Otherwise that could hit what is sent anew by the same name.
        let tidied = self.behind.tidied(&server.id);
        stoppable(async {
            tidied.await;
            Ok(())
        })
        .await?;
        opened.remote.sweep().await?;
        Ok(opened.remote.clone())
    }

    /// Connects to a server as it was filled in just now, with a `secret` that isn't kept yet.
    pub async fn renew(&self, server: &Server, secret: &str) -> Came {
        self.begin(server, secret).await.map(|_| ())
    }

    async fn begin(&self, server: &Server, secret: &str) -> Came<Rc<Opened>> {
        self.end(&server.id);
        let oldest = {
            let all = self.all.borrow();
            all.first()
                .filter(|_| all.len() == MOST)
                .map(|oldest| oldest.id.clone())
        };
        if let Some(oldest) = oldest {
            self.end(&oldest);
        }
        let opened = Rc::new(self.open(server, secret).await?);
        self.all.borrow_mut().push(Rc::clone(&opened));
        Ok(opened)
    }

    async fn open(&self, server: &Server, secret: &str) -> Came<Opened> {
        let behind = self.behind.on(&server.id);
        let (remote, session) = match &server.access {
            Access::Sftp(sftp) => {
                // It goes on when the person stops what it is opened for, as it is the page's.
                let access = sftp.clone();
                let opens = self.behind.here(async move { session_to(&access).await });
                let session = stoppable(opens).await?;
                let files = Files::of(&session, &server.id, &sftp.folder, &behind);
                (Remote::Sftp(Rc::new(files)), Some(session))
            }
            Access::WebDav(access) => {
                get_leave(&access.address).await?;
                (Remote::Dav(Rc::new(Dav::of(access, secret, &behind)?)), None)
            }
            Access::S3(access) => {
                get_leave(&access.address).await?;
                (
                    Remote::S3(Rc::new(Buckets::of(&server.id, access, secret, &behind)?)),
                    None,
                )
            }
        };
        Ok(Opened {
            id: server.id.clone(),
            remote,
            session,
        })
    }

    /// Ends the connection to the server with this `id`, if there is one.
    pub fn end(&self, id: &str) {
        let mut all = self.all.borrow_mut();
        let Some(at) = all.iter().position(|opened| opened.id == id) else {
            return;
        };
        let opened = all.remove(at);
        // What is tidied up there still needs the connection.
        let tidied = self.behind.tidied(id);
        run::spawn(async move {
            tidied.await;
            opened.close();
        });
    }
}

/// Asks the person whether this plugin may reach the server, unless they have said so already.
async fn get_leave(address: &str) -> Came {
    let url = Url::parse(address).unwrap_or_default();
    let origin = url.origin().unwrap_or_default();
    if servers::all().await?.contains(&origin) || servers::add(&origin).await? {
        return Ok(());
    }
    Err(Wrong::said(say!(
        "You didn't let the plugin reach {host}",
        host = url.server()
    )))
}
