//! A server that speaks WebDAV: <https://www.rfc-editor.org/rfc/rfc4918>. A path here is what stands behind the server in an
//! address, so each one is written as the server itself writes it.

pub mod sign_in;

use crate::bytes::Same;
use crate::parallel::Behind;
use crate::reasons::{Came, Wrong, taken};
use crate::remote::{Entry, Hears, More, Step};
use crate::server::WebDav;
use crate::web::{bytes_in, range_of, reason_by, send};
use crate::xml::{self, Element};
use glint_num::{nearest_f64, saturating_u64};
use glint_plugin::fault::Fault;
use glint_plugin::files::Item;
use glint_plugin::js::{self, decode_uri, encode_uri};
use glint_plugin::letters::is_word;
use glint_plugin::net::{Response, request};
use glint_plugin::say;
use glint_plugin::talk::Going;
use glint_plugin::url::Url;
use sign_in::SignIn;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// What there is to know of each file. The answer has only that.
const WANTED: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"DAV:\"><d:prop>",
    "<d:resourcetype/><d:getcontentlength/><d:getlastmodified/></d:prop></d:propfind>"
);

thread_local! {
    /// The addresses of new files that were cut off on their way, and how many bytes of each went off at most. Some servers
    /// keep the half of such a one.
    static HALVES: RefCell<BTreeMap<String, u64>> = const { RefCell::new(BTreeMap::new()) };
}

/// How much is compared at each end of what is there of a large file.
const END: u64 = 4 << 20;

/// What goes along with a request.
#[derive(Default)]
struct Along<'a> {
    headers: Vec<(&'static str, String)>,
    text: Option<&'static str>,
    /// A file, and who hears how many bytes of it have gone by now.
    file: Option<(&'a Item, Tells)>,
}

/// Is told how far a file has gone: so many bytes of it.
type Tells = Rc<dyn Fn(u64) -> Going<Came>>;

impl Along<'_> {
    fn with(headers: Vec<(&'static str, String)>) -> Self {
        Self {
            headers,
            ..Self::default()
        }
    }
}

/// The files below the address of a server.
pub struct Dav {
    origin: String,
    /// Where the person begins.
    path: String,
    address: String,
    user: String,
    password: String,
    /// How the server wants to be signed in to, once it has said that.
    sign_in: RefCell<Option<SignIn>>,
    behind: Behind,
}

impl Dav {
    /// Those of a server with this `password`.
    ///
    /// # Errors
    ///
    /// When its address is none.
    pub fn of(server: &WebDav, password: &str, behind: &Behind) -> Came<Self> {
        let address = Url::parse(&server.address);
        let origin = address.as_ref().and_then(Url::origin);
        let (Some(address), Some(origin)) = (address, origin) else {
            return Err(Wrong::said(say!(
                "“{address}” isn't the address of a server",
                address = &server.address
            )));
        };
        Ok(Self {
            origin,
            path: address.path,
            address: server.address.clone(),
            user: server.user.clone(),
            password: password.to_owned(),
            sign_in: RefCell::new(None),
            behind: behind.clone(),
        })
    }

    async fn ask(&self, method: &str, path: &str, along: &Along<'_>) -> Came<Response> {
        let mut is_second = false;
        loop {
            let mut asks = request(method, format!("{}{path}", self.origin));
            for (name, value) in &along.headers {
                asks = asks.header(name, value.clone());
            }
            let authorization = match &*self.sign_in.borrow() {
                Some(sign_in) => Some(sign_in.authorization(method, path)?),
                None => None,
            };
            if let Some(authorization) = authorization {
                asks = asks.header("authorization", authorization);
            }
            if let Some(text) = along.text {
                asks = asks.sends(text.as_bytes());
            }
            if let Some((file, tells)) = &along.file {
                let (tells, mut far) = (Rc::clone(tells), 0);
                asks = asks.sends_file_by(file.pieces(0), file.size, move |count| {
                    far += count as u64;
                    let told = tells(far);
                    async { told.await.map_err(Fault::from) }
                });
            }
            let answer = send(asks).await?;
            if answer.is_ok() {
                return Ok(answer);
            }
            // What Digest signs with holds only for a time, and then the server wants it anew.
            let can_sign_in = answer.status == 401 && !self.user.is_empty() && !is_second;
            let asked = answer.header("www-authenticate");
            let asked = asked.filter(|asked| can_sign_in && !asked.is_empty());
            let Some(asked) = asked else {
                return Err(Wrong::no(self.reason_in(&answer, method)));
            };
            let sign_in = SignIn::for_what(&asked, &self.user, &self.password)?;
            *self.sign_in.borrow_mut() = Some(sign_in);
            is_second = true;
        }
    }

    fn reason_in(&self, answer: &Response, method: &str) -> String {
        match answer.status {
            401 if self.user.is_empty() => say!("The server wants a user and a password"),
            401 => say!("The server doesn't take this user and password"),
            // What is there already can't be made.
            405 if method == "MKCOL" => taken(),
            // It gives its lists by WebDAV, and takes nothing.
            405 if method != "PROPFIND" => say!("This server can't do that"),
            405 => say!("This address doesn't speak WebDAV"),
            409 => say!("The folder that it goes into isn't there"),
            412 => taken(),
            423 => say!("It is locked on the server, as somebody has it open"),
            _ => reason_by(answer, &self.address),
        }
    }

    /// Asks for something whose answer has nothing to read. A 207 has many parts, which say what wasn't done.
    async fn does(&self, method: &str, path: &str, along: &Along<'_>) -> Came<u64> {
        Ok(self.ask(method, path, along).await?.status)
    }

    /// See [`crate::remote::Remote::start`].
    #[must_use]
    pub fn start(&self) -> Vec<Step> {
        vec![Step {
            name: String::new(),
            path: self.path.clone(),
        }]
    }

    /// See [`crate::remote::Remote::list`].
    pub async fn list(&self, path: &str) -> Came<Vec<Entry>> {
        let along = Along {
            headers: vec![
                ("depth", "1".into()),
                ("content-type", "application/xml; charset=utf-8".into()),
            ],
            text: Some(WANTED),
            file: None,
        };
        let answer = self.ask("PROPFIND", path, &along).await?;
        if answer.status != 207 {
            return Err(Wrong::said(say!("This address doesn't speak WebDAV")));
        }
        let text = answer.text().await?;
        let all = xml::read(&text)?;
        let here = decoded(path);
        let base = Url::parse(&format!("{}{path}", self.origin)).unwrap_or_default();
        let entries = all.all("response").map(|response| entry_of(response, &base));
        let entries: Came<Vec<Entry>> = entries.collect();
        Ok(entries?
            .into_iter()
            .filter(|entry| decoded(&entry.path) != here)
            .collect())
    }

    /// See [`crate::remote::Remote::read`].
    pub async fn read(
        &self,
        file: &Entry,
        length: Option<u64>,
        each: &mut impl AsyncFnMut(&[u8]) -> Came<More>,
    ) -> Came {
        if file.size == Some(0.0) {
            return Ok(());
        }
        let along = Along::with(range_of(file, length).into_iter().collect());
        bytes_in(self.ask("GET", &file.path, &along).await?, length, each).await
    }

    /// How much there is at `path` of a `file` that was cut off, if the server lets anybody see that. Other bytes, or
    /// more than went off, are somebody else's, and an error. Of a large one only the ends are compared: to read all of
    /// it would take as long as sending it did.
    async fn part_at(&self, path: &str, file: &Item) -> Came<Option<u64>> {
        let all = match self.ask("GET", path, &Along::default()).await {
            Ok(all) => all,
            Err(Wrong::No(_)) => return Ok(None),
            Err(wrong) => return Err(wrong),
        };
        let size = all.header("content-length").map_or(0.0, |length| js::number(&length));
        let size = saturating_u64(size);
        let is_large = size > 2 * END;
        let same = same_in(file, all, 0, is_large.then_some(END)).await?;
        let address = format!("{}{path}", self.origin);
        let most = HALVES.with(|halves| halves.borrow().get(&address).copied().unwrap_or(0));
        let Some(count) = same.filter(|count| *count <= most && size <= most) else {
            // Some servers give a page for what isn't there.
            return if self.is_there(path).await? {
                Err(Wrong::no(taken()))
            } else {
                Ok(None)
            };
        };
        if !is_large {
            return Ok(Some(count));
        }
        let at = size - END;
        let range = format!("bytes={at}-{}", size - 1);
        let end = self.ask("GET", path, &Along::with(vec![("range", range)])).await?;
        // Some servers give the whole file though they were asked for a part.
        let from = if end.status == 206 { at } else { 0 };
        match same_in(file, end, from, None).await? {
            Some(_) => Ok(Some(size)),
            None => Err(Wrong::no(taken())),
        }
    }

    /// Whether the server knows of anything at `path`.
    async fn is_there(&self, path: &str) -> Came<bool> {
        let along = Along::with(vec![("depth", "0".into())]);
        match self.does("PROPFIND", path, &along).await {
            Ok(_) => Ok(true),
            Err(Wrong::No(_)) => Ok(false),
            Err(wrong) => Err(wrong),
        }
    }

    /// See [`crate::remote::Remote::write`].
    pub async fn write(self: &Rc<Self>, path: &str, file: &Item, sent: &Hears, is_new: bool) -> Came {
        let address = format!("{}{path}", self.origin);
        // One that can't be read fails here, and not as though the server were gone.
        file.bytes_from(0, Some(1)).await?;
        let was_cut_off = HALVES.with(|halves| halves.borrow().contains_key(&address));
        let is_over = !is_new || (was_cut_off && self.part_at(path, file).await?.is_some());
        // Nextcloud and ownCloud give the file its own date by this.
        let mut headers = vec![("x-oc-mtime", js::text((file.modified / 1000.0).floor()))];
        if !is_over {
            // Somebody else can have put one there since the folder was listed.
            headers.push(("if-none-match", "*".into()));
        }
        // All of it goes off once more when the server wants a new sign-in. That is told only once.
        let gone = Rc::new(Cell::new(0));
        let tells: Tells = {
            let (gone, sent) = (Rc::clone(&gone), Rc::clone(sent));
            Rc::new(move |far: u64| {
                let more = far.saturating_sub(gone.get());
                gone.set(gone.get() + more);
                sent(nearest_f64(more))
            })
        };
        let along = Along {
            headers,
            text: None,
            file: Some((file, tells)),
        };
        let put = self.does("PUT", path, &along).await;
        let Err(wrong) = put else {
            HALVES.with(|halves| halves.borrow_mut().remove(&address));
            return Ok(());
        };
        if is_new && !matches!(wrong, Wrong::No(_)) {
            HALVES.with(|halves| {
                let mut halves = halves.borrow_mut();
                let most = halves.entry(address.clone()).or_default();
                *most = gone.get().max(*most);
            });
            let (this, path, file) = (Rc::clone(self), path.to_owned(), file.clone());
            self.behind.later(async move {
                let size = this.part_at(&path, &file).await?;
                // What has come whole stays, and the next time the file goes over it.
                if size.is_some_and(|size| size != saturating_u64(file.size)) {
                    this.does("DELETE", &path, &Along::default()).await?;
                    HALVES.with(|halves| halves.borrow_mut().remove(&address));
                }
                Ok(())
            });
        }
        Err(wrong)
    }

    /// Makes a folder.
    pub async fn make_folder(&self, path: &str) -> Came {
        self.does("MKCOL", path, &Along::default()).await.map(|_| ())
    }

    /// Gives it another name in the same folder.
    pub async fn rename(&self, entry: &Entry, name: &str) -> Came {
        let path = entry.path.strip_suffix('/').unwrap_or(&entry.path);
        let folder = path.split_at(path.rfind('/').map_or(0, |at| at + 1)).0;
        let to = format!("{}{}", self.origin, Self::child_of(folder, name, entry.is_folder));
        let along = Along::with(vec![("destination", to), ("overwrite", "F".into())]);
        if self.does("MOVE", &entry.path, &along).await? == 207 {
            return Err(Wrong::no(say!("The server didn't rename all that is in it")));
        }
        Ok(())
    }

    /// Removes a file, or a folder with all that is in it.
    pub async fn remove(&self, entry: &Entry) -> Came {
        if self.does("DELETE", &entry.path, &Along::default()).await? == 207 {
            return Err(Wrong::no(say!("The server didn't remove all that is in it")));
        }
        Ok(())
    }

    /// See [`crate::remote::Remote::child_of`].
    #[must_use]
    pub fn child_of(path: &str, name: &str, is_folder: bool) -> String {
        format!("{path}{}{}", encode_uri(name), if is_folder { "/" } else { "" })
    }

    /// The address of a file. Whoever opens it has to sign in.
    #[must_use]
    pub fn link_to(&self, file: &Entry) -> String {
        format!("{}{}", self.origin, file.path)
    }
}

/// How many bytes an answer has, or the first `length` of it, if they are those of `file` from `at` on. `None` as soon as one
/// is another.
async fn same_in(file: &Item, answer: Response, at: u64, length: Option<u64>) -> Came<Option<u64>> {
    let mut same = Same::as_in(file, at);
    bytes_in(answer, length, &mut async |there: &[u8]| {
        Ok(if same.takes(there).await? {
            More::Wanted
        } else {
            More::Enough
        })
    })
    .await?;
    Ok(same.is_same.then_some(same.count))
}

/// What a server says of one file in the folder at `base`. The file's own address can be only a path there, or a name.
fn entry_of(response: &Element<'_>, base: &Url) -> Came<Entry> {
    // It can be said in several parts. Things that a file doesn't have are named too, with a 404.
    let known = response
        .all("propstat")
        .filter(|part| !says_no(part.text_at(&["status"])));
    let properties: Vec<&Element<'_>> = known
        .flat_map(|part| part.all("prop"))
        .flat_map(|all| &all.children)
        .collect();
    let text = |name: &str| {
        let property = properties.iter().find(|property| property.name == name);
        property.map_or("", |property| property.text_at(&[]))
    };
    let is_collection = |kind: &&&Element<'_>| kind.all("collection").next().is_some();
    let kinds = properties.iter().filter(|property| property.name == "resourcetype");
    let is_folder = kinds.filter(is_collection).count() > 0;
    let href = response.text_at(&["href"]);
    let Some(address) = base.join(href) else {
        return Err(Wrong::said(say!("The server's answer can't be read")));
    };
    let plain = address.path.trim_end_matches('/');
    let path = format!("{plain}{}", if is_folder { "/" } else { "" });
    let size = text("getcontentlength");
    Ok(Entry {
        name: decoded(plain.rsplit('/').next().unwrap_or_default()),
        path,
        is_folder,
        is_link: false,
        size: (!is_folder && !size.is_empty())
            .then(|| js::number(size))
            .filter(|size| size.is_finite()),
        modified: js::date(text("getlastmodified")),
    })
}

/// Whether a status is none of those that say that all went well: "HTTP/1.1 404 Not Found".
fn says_no(status: &str) -> bool {
    status.split(' ').skip(1).any(|part| {
        let mut letters = part.chars();
        let is_no = matches!(letters.next(), Some('1' | '3' | '4' | '5'));
        let mut is_digit = || letters.next().is_some_and(|letter| letter.is_ascii_digit());
        let is_code = is_no && is_digit() && is_digit();
        is_code && !letters.next().is_some_and(is_word)
    })
}

/// A path as a person reads it, without a `/` at its end. Two that lead to one thing are the same here.
fn decoded(path: &str) -> String {
    let plain = path.strip_suffix('/').unwrap_or(path);
    decode_uri(plain).unwrap_or_else(|| {
        // Its letters aren't in UTF-8, so each byte is taken for one.
        let mut text = String::new();
        let mut parts = plain.split('%');
        text.push_str(parts.next().unwrap_or_default());
        for part in parts {
            let code = part.get(..2).and_then(|code| u8::from_str_radix(code, 16).ok());
            match code {
                Some(code) if part.as_bytes().iter().take(2).all(u8::is_ascii_hexdigit) => {
                    text.push(char::from(code));
                    text.push_str(part.get(2..).unwrap_or_default());
                }
                _ => {
                    text.push('%');
                    text.push_str(part);
                }
            }
        }
        text
    })
}
