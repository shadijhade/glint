//! What the code of a plugin asks Glint for, and how each of it is done.

use super::super::files::{Written, to_run_in};
use super::super::finds::Wanted;
use super::super::given::{Kind, is_same};
use super::super::net::{address, server};
use super::super::pictures::{self, Rest, in_turn};
use super::super::plans;
use super::super::programs::{About, Program, open_with};
use super::super::talk::{Doing, Hears, broken, just, nothing, worked};
use super::super::thumbnails;
use super::super::wish::{AskedLook, Picks, Reply};
use super::super::{Error, passwords};
use super::*;
use crate::fsx::tidy;
use glint_model::paths::into_text;
use glint_model::plugins::agents::AgentAsk;
use glint_model::plugins::ask::{
    Ask, FileAsk, FindAsk, KeptAsk, NetAsk, PickedAsk, PictureAsk, RunAsk, SecretAsk, ServerAsk, Step, WindowAsk, Word,
};
use glint_model::plugins::extensions;
use glint_model::plugins::look::LookAsk;
use glint_model::plugins::picture::{Size, Written as Recipe};
use glint_model::plugins::wire::NoMessage;
use glint_win::locale::from_oem;
use std::path::Path;

/// Where a program runs: in the `folder` that the code names, or in Windows' own.
///
/// # Errors
///
/// When there is no such folder.
fn runs_in(folder: Option<&str>) -> Result<PathBuf, Failure> {
    if let Some(folder) = folder {
        return to_run_in(folder);
    }
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Ok(windows.into())
}

/// Whether what comes of `ask` stays when the code has ended, and would be there twice if it were asked again.
fn acts(ask: &Ask) -> bool {
    match ask {
        Ask::File(ask) => matches!(ask, FileAsk::Create { .. } | FileAsk::Make { .. }),
        Ask::Run(ask) => matches!(ask, RunAsk::Start { .. }),
        Ask::Net(NetAsk::Begin { request, .. }) => !matches!(request.method.as_str(), "GET" | "HEAD"),
        Ask::Window(_) => true,
        Ask::Look(ask) => ask.acts() || matches!(ask, LookAsk::Save { .. }),
        Ask::Agent(ask) => matches!(ask, AgentAsk::Ask { .. }),
        Ask::Net(_)
        | Ask::Find(_)
        | Ask::Picture(_)
        | Ask::Kept(_)
        | Ask::Secret(_)
        | Ask::Picked(_)
        | Ask::Server(_) => false,
    }
}

impl Hears for Process {
    fn asked(self: Arc<Self>, ask: Ask, bytes: Arc<[u8]>) -> Doing {
        if acts(&ask) {
            self.has_acted.store(true, Ordering::Relaxed);
        }
        match ask {
            Ask::File(ask) => Doing::work(move || self.file(ask, &bytes)),
            Ask::Find(ask) => self.find(ask),
            Ask::Picture(ask) => self.picture(ask, bytes),
            Ask::Run(ask) => self.run(ask, bytes),
            Ask::Net(ask) => self.net(ask, bytes),
            Ask::Kept(ask) => Doing::work(move || match ask {
                KeptAsk::Get { key } => self.stored.get(&key).map(just),
                KeptAsk::Set { key, value } => self.stored.set(&key, value).map(|()| nothing()),
            }),
            Ask::Secret(ask) => Doing::work(move || match ask {
                SecretAsk::Get { key } => Ok(just(json!(passwords::get(&self.id, &key)?))),
                SecretAsk::Set { key, value } => {
                    passwords::set(&self.id, &key, value.as_deref(), &self.given).map(|()| nothing())
                }
            }),
            Ask::Picked(ask) => self.picked(ask),
            Ask::Server(ask) => self.server(ask),
            Ask::Window(ask) => self.window(ask),
            Ask::Look(ask) => Doing::wait(self.look(ask)),
            Ask::Agent(ask) => self.agent(ask),
        }
    }

    fn told(self: Arc<Self>, word: Word, bytes: Arc<[u8]>) {
        match word {
            Word::Show { page, version, shown } => self.show(page, version, shown, bytes),
            Word::Progress { page, far } => {
                self.with(page, |running| running.tell(|news| news.progress = Some(far)));
            }
            Word::Notify { page, text } => {
                self.with(page, |running| running.tell(|news| news.notice = Some(text)));
            }
            Word::Close { page } => {
                self.with(page, |running| {
                    running.is_over = true;
                    let _ = running.events.send(Event::Over(Ok(())));
                });
                self.agents.closes(page);
            }
        }
    }

    fn misheard(&self, why: &Failure) {
        self.note(&why.to_string());
    }

    fn ended(self: Arc<Self>, how: Result<(), NoMessage>) {
        // It may go on, though it says nothing more.
        let _ = self.child.kill();
        let status = self.child.wait();
        let ran_full = self.ran_full();
        let mut now = self.now();
        if now.stage != Stage::Ending {
            let why = match how {
                Ok(()) | Err(NoMessage::Pipe(_)) if ran_full => Stopped::Full,
                Ok(()) | Err(NoMessage::Pipe(_)) => Stopped::Ended,
                Err(other) => Stopped::Broken(other.to_string()),
            };
            let status = status.map_or_else(|error| error.to_string(), |status| status.to_string());
            self.note(&format!("{why} ({status})"));
            now.why = Some(why);
        }
        now.stage = Stage::Ended;
        self.ready.close();
        let why = now.why.clone().unwrap_or(Stopped::Ended);
        for running in now.pages.values_mut() {
            // Whoever waits for an answer to one of these goes with it.
            running.wishes.clear();
            running.looks.clear();
            if !std::mem::replace(&mut running.is_over, true) {
                let _ = running.events.send(Event::Over(Err(why.clone())));
            }
        }
        drop(now);
        self.finds.end_all();
        self.pictures.rests.end_all();
        self.programs.begun.end_all();
        self.net.begun.end_all();
        self.agents.end_all();
        self.files.end();
    }
}

impl Process {
    /// Does what the code wants of its files, on a thread that may block. The `bytes` came with that.
    ///
    /// # Errors
    ///
    /// When it may not have it, or Windows can't.
    fn file(&self, ask: FileAsk, bytes: &[u8]) -> Result<Answer, Failure> {
        let files = &self.files;
        Ok(just(match ask {
            FileAsk::Stat { path } => json!(files.stat(&path)?),
            FileAsk::List { path } => json!(files.list(&path)?),
            FileAsk::Named { place } => json!(files.named(&place)?),
            FileAsk::Read { path, at, length } => {
                let (size, bytes) = files.read(&path, at, length)?;
                return Ok((json!({ "size": size }), bytes.into()));
            }
            FileAsk::Total { path } => {
                let (size, files) = files.total(&path)?;
                json!({ "size": size, "files": files })
            }
            FileAsk::Hash { path, at, length } => json!(files.hash(&path, at, length)?),
            FileAsk::Identity { path } => {
                let (id, links) = files.identity(&path)?;
                json!({ "id": id, "links": links })
            }
            FileAsk::Create {
                path,
                over,
                by_program,
                modified,
                downloaded,
            } => {
                let how = Written {
                    by_program,
                    modified,
                    downloaded,
                };
                let (file, path) = files.create(&path, over, how)?;
                json!({ "file": file, "path": path })
            }
            FileAsk::Write { file } => json!(files.write(file, bytes)?),
            FileAsk::Finish { file } => json!(files.finish(file)?),
            FileAsk::Drop { file } => json!(files.drop(file)),
            FileAsk::Make { path } => json!(files.make(&path)?),
            FileAsk::Temporary { owner } => json!(files.temporary(owner)?),
        }))
    }

    /// Looks for what the code wants to find.
    fn find(self: Arc<Self>, ask: FindAsk) -> Doing {
        match ask {
            FindAsk::Start {
                owner,
                path,
                names,
                types,
                skip,
            } => Doing::work(move || {
                let find = Find::begin(&self.files, &path, Wanted::new(names, types, &skip))?;
                Ok(just(json!(self.keeps(&self.finds, owner, find)?)))
            }),
            FindAsk::Next { find: number } => Doing::wait(async move {
                let find = self.finds.get(number)?;
                let (answer, is_done) = find.until_over(find.it.next()).await?;
                if is_done {
                    self.finds.end(number);
                }
                Ok(answer)
            }),
            FindAsk::Drop { find } => {
                self.finds.end(find);
                Doing::done(Ok(nothing()))
            }
        }
    }

    /// Makes what the code wants of a picture. The `bytes` are what that comes from, if it is no file.
    fn picture(self: Arc<Self>, ask: PictureAsk, bytes: Arc<[u8]>) -> Doing {
        match ask {
            PictureAsk::Size { owner, picture } => {
                let size = self.makes(owner, picture, bytes, |this, picture, wanted| {
                    let (Size { width, height }, pages) = pictures::size(&this.files, picture, wanted)?;
                    Ok(just(json!({ "width": width, "height": height, "pages": pages })))
                });
                Doing::wait(size)
            }
            PictureAsk::Pixels { owner, picture } => {
                let pixels = self.makes(owner, picture, bytes, |this, picture, wanted| {
                    let (Size { width, height }, rgba) = pictures::pixels(&this.files, picture, wanted)?;
                    Ok((json!({ "width": width, "height": height }), rgba.into()))
                });
                Doing::wait(pixels)
            }
            PictureAsk::Encode {
                owner,
                picture,
                format,
                quality,
            } => Doing::wait(async move {
                let file = self.pictures.file().await;
                let written = self.makes(owner, picture, bytes, move |this, picture, wanted| {
                    let bytes = pictures::encoded(&this.files, picture, (format, quality), wanted)?;
                    let size = bytes.len();
                    let (first, rest) = Rest::of(bytes, file);
                    let rest = rest.map(|rest| this.keeps(&this.pictures.rests, owner, rest));
                    Ok((json!({ "size": size, "rest": rest.transpose()? }), first.into()))
                });
                written.await
            }),
            PictureAsk::Rest { rest } => {
                let next = self.pictures.rests.get(rest).map(|rest| rest.it.next());
                if matches!(next, Ok((_, true))) {
                    self.pictures.rests.end(rest);
                }
                Doing::done(next.map(|(bytes, _)| (Json::Null, bytes.into())))
            }
        }
    }

    /// What `make` makes of the picture that the code has `written` down for the call `owner`.
    ///
    /// # Errors
    ///
    /// When there is no such picture, or whatever `make` says.
    fn makes(
        self: Arc<Self>,
        owner: Option<u64>,
        written: Recipe,
        bytes: Arc<[u8]>,
        make: impl FnOnce(&Self, &Picture, &dyn Fn() -> bool) -> Result<Answer, Failure> + Send + 'static,
    ) -> impl Future<Output = Result<Answer, Failure>> + Send {
        in_turn(move || {
            let picture = written.read(&bytes).map_err(broken)?;
            make(&self, &picture, &|| self.now().is_under_way(owner))
        })
    }

    /// Runs a program for the code, or goes on with one. The `bytes` are for it.
    fn run(self: Arc<Self>, ask: RunAsk, bytes: Arc<[u8]>) -> Doing {
        let begun = &self.programs.begun;
        match ask {
            RunAsk::Start {
                owner,
                program,
                args,
                folder,
                env,
                input,
                to_end,
            } => Doing::wait(async move {
                let this = self.clone();
                let about = worked(move || {
                    Ok(About {
                        program: this.programs.find(&program)?,
                        args,
                        folder: runs_in(folder.as_deref())?,
                        env: env.unwrap_or_default(),
                        without: Vec::new(),
                        reads: input,
                        to_end,
                    })
                });
                let about = about.await?;
                let turn = self.programs.turn().await;
                if !self.now().is_under_way(owner) {
                    return Err(Failure::Cancelled);
                }
                let program = worked(move || Program::start(about, turn)).await?;
                Ok(just(json!(self.keeps(&self.programs.begun, owner, program)?)))
            }),
            RunAsk::Find { program } => Doing::work(move || Ok(just(json!(self.programs.has(&program)?)))),
            RunAsk::Text {} => Doing::work(move || {
                let text = from_oem(&bytes).map_or_else(|| String::from_utf8_lossy(&bytes).into_owned(), into_text);
                Ok(just(json!(text)))
            }),
            RunAsk::Read { run } => Doing::wait(async move {
                let program = self.programs.begun.get(run)?;
                let (answer, is_all) = program.until_over(program.it.read()).await?;
                if is_all {
                    self.programs.begun.end(run);
                }
                Ok(answer)
            }),
            RunAsk::Write { run } => match begun.get(run) {
                Ok(program) => Doing::wait(async move {
                    program.until_over(program.it.write(bytes)).await??;
                    Ok(nothing())
                }),
                Err(failure) => Doing::done(Err(failure)),
            },
            RunAsk::End { run } => {
                let program = begun.get(run);
                Doing::done(program.map(|program| program.it.end()).map(|()| nothing()))
            }
            RunAsk::Stop { run } => {
                begun.end(run);
                Doing::done(Ok(nothing()))
            }
        }
    }

    /// Asks another computer for the code, or goes on with that. The `bytes` are for it.
    fn net(self: Arc<Self>, ask: NetAsk, bytes: Arc<[u8]>) -> Doing {
        let begun = &self.net.begun;
        match ask {
            NetAsk::Begin { owner, request } => {
                let number = self
                    .net
                    .send(&request)
                    .and_then(|exchange| self.keeps(begun, owner, exchange));
                Doing::done(number.map(|number| just(json!(number))))
            }
            NetAsk::Write { net } => match begun.get(net) {
                Ok(exchange) => Doing::wait(async move {
                    exchange.until_over(exchange.it.write(bytes)).await?;
                    Ok(nothing())
                }),
                Err(failure) => Doing::done(Err(failure)),
            },
            NetAsk::End { net } => {
                let exchange = begun.get(net);
                Doing::done(exchange.map(|exchange| exchange.it.end()).map(|()| nothing()))
            }
            NetAsk::Answer { net } => Doing::wait(async move {
                let exchange = self.net.begun.get(net)?;
                exchange.until_over(exchange.it.answer()).await?
            }),
            NetAsk::Read { net } => Doing::wait(async move {
                let exchange = self.net.begun.get(net)?;
                let bytes = exchange.until_over(exchange.it.read()).await??;
                if bytes.is_empty() {
                    self.net.begun.end(net);
                }
                Ok((Json::Null, bytes.into()))
            }),
            NetAsk::Drop { net } => {
                begun.end(net);
                Doing::done(Ok(nothing()))
            }
            NetAsk::Nearby { port } => {
                Doing::wait(async move { self.net.devices(port).await.map(|devices| just(json!(devices))) })
            }
        }
    }

    /// Does what the code wants of the folders and files that the person picks for it.
    fn picked(self: Arc<Self>, ask: PickedAsk) -> Doing {
        match ask {
            PickedAsk::Folder { page, title } => Doing::wait(self.picks(page, Picks::Folder, title)),
            PickedAsk::File { page, title, types } => match extensions(&types.unwrap_or_default()) {
                Ok(types) => Doing::wait(self.picks(page, Picks::File(types), title)),
                Err(_) => Doing::done(Err(broken("a type is an extension without its dot"))),
            },
            PickedAsk::Folders {} => Doing::work(move || Ok(just(json!(self.files.picked(true))))),
            PickedAsk::Files {} => Doing::work(move || Ok(just(json!(self.files.picked(false))))),
            PickedAsk::Forget { path } => Doing::work(move || {
                self.gives_back(Kind::Folder, &path)?;
                self.gives_back(Kind::File, &path).map(|()| nothing())
            }),
        }
    }

    /// Has the person pick `what` for the plugin, which it has from then on.
    ///
    /// # Errors
    ///
    /// When it can't have any, or nobody waits for it on the page `page`.
    async fn picks(self: Arc<Self>, page: u64, what: Picks, title: Option<String>) -> Result<Answer, Failure> {
        if !self.files.takes_picked() {
            let why = "nothing in \"may\" is about what is \"picked\"";
            return Err(Failure::Refused(why.into()));
        }
        let title = title.as_deref().map(plans::title).transpose()?;
        let is_folder = what == Picks::Folder;
        let picked = self.hears_of(page, |answer| Wish::Pick { what, title, answer }).await?;
        let Some(picked) = picked else {
            return Ok(nothing());
        };
        worked(move || {
            let odd = |path: PathBuf| Failure::Said(Error::OddName(into_text(path)).to_string());
            let path = picked.to_str().ok_or_else(|| odd(picked.clone()))?;
            self.given
                .add(if is_folder { Kind::Folder } else { Kind::File }, path)?;
            self.files.pick(self.given.picked());
            let all = self.files.picked(is_folder);
            Ok(just(json!(all.iter().find(|item| is_same(&item.path, path)))))
        })
        .await
    }

    /// Does what the code wants of the servers that the person lets it reach.
    fn server(self: Arc<Self>, ask: ServerAsk) -> Doing {
        match ask {
            ServerAsk::Add { page, address } => Doing::wait(self.adds(page, address)),
            ServerAsk::All {} => Doing::done(Ok(just(json!(self.given.now().servers)))),
            ServerAsk::Forget { address } => {
                Doing::work(move || self.gives_back(Kind::Server, &server(&address)?).map(|()| nothing()))
            }
        }
    }

    /// Asks the person whether the plugin may reach the server at `address` from now on.
    ///
    /// # Errors
    ///
    /// When it can't reach any, or nobody waits for it on the page `page`.
    async fn adds(self: Arc<Self>, page: u64, address: String) -> Result<Answer, Failure> {
        if !self.net.takes_servers() {
            let why = "nothing in \"may\" is about \"added\" servers";
            return Err(Failure::Refused(why.into()));
        }
        let address = server(&address)?;
        if self.given.has_server(&address) {
            return Ok(just(json!(true)));
        }
        let wanted = address.clone();
        let is_agreed = self
            .hears_of(page, |answer| Wish::Server {
                address: wanted,
                answer,
            })
            .await?;
        if is_agreed {
            worked(move || self.given.add(Kind::Server, &address)).await?;
        }
        Ok(just(json!(is_agreed)))
    }

    /// Does what the code wants in the window that shows its page.
    fn window(self: Arc<Self>, ask: WindowAsk) -> Doing {
        match ask {
            WindowAsk::Open { page, path, with, args } => {
                Doing::work(move || self.opens(page, &path, with.as_deref(), &args).map(|()| nothing()))
            }
            WindowAsk::Reveal { page, path } => Doing::work(move || {
                let (path, _) = self.files.to_show(&path)?;
                self.in_window(page, |running| {
                    let _ = running.events.send(Event::Reveal(path));
                })?;
                Ok(nothing())
            }),
            WindowAsk::Visit { page, address } => Doing::wait(self.visits(page, address)),
            WindowAsk::Copy { page, text } => {
                let copied = self.in_window(page, |running| {
                    let _ = running.events.send(Event::Copy(text));
                });
                Doing::done(copied.map(|()| nothing()))
            }
            WindowAsk::Plan { page, title, steps } => Doing::wait(self.plans(page, title, steps)),
            WindowAsk::Renew { page } => Doing::work(move || {
                self.in_window(page, |_| {})?;
                tidy(thumbnails::give_up(&self.thumbnails, &self.id));
                self.with(page, |running| {
                    let _ = running.events.send(Event::Renew);
                });
                Ok(nothing())
            }),
        }
    }

    /// Opens what is at `path` for the person: `with` a program, which gets `args` too, or as Glint does.
    ///
    /// # Errors
    ///
    /// When the code may not have it opened, or nobody waits for it on the page `page`.
    fn opens(&self, page: u64, path: &str, with: Option<&str>, args: &[String]) -> Result<(), Failure> {
        let Some(program) = with else {
            let (path, is_folder) = self.files.to_open(path)?;
            return self.in_window(page, |running| {
                let _ = running.events.send(Event::Open { path, is_folder });
            });
        };
        let program = self.programs.find(program)?;
        let (path, item) = self.files.to_show(path)?;
        let folder = if item.is_folder { Some(&*path) } else { path.parent() };
        self.in_window(page, |_| {})?;
        open_with(&program, args, &path, folder.unwrap_or_else(|| Path::new(r"C:\")))?;
        crate::recent::used(std::slice::from_ref(&path));
        Ok(())
    }

    /// Opens the web page at `wanted` in the browser. When the plugin can't reach that by itself, the person sees the
    /// address first: it can have something in it that they don't want to tell.
    ///
    /// # Errors
    ///
    /// When it is no address of one, or nobody waits for it on the page `page`.
    async fn visits(self: Arc<Self>, page: u64, wanted: String) -> Result<Answer, Failure> {
        let url = address(&wanted)?;
        let (visit, shown) = (Event::Visit(url.to_string()), url.to_string());
        if self.net.lets(&url).is_ok() {
            self.in_window(page, |running| {
                let _ = running.events.send(visit);
            })?;
            return Ok(nothing());
        }
        let is_agreed = self
            .hears_of(page, |answer| Wish::Visit { address: shown, answer })
            .await?;
        if is_agreed {
            self.with(page, |running| {
                let _ = running.events.send(visit);
            });
        }
        Ok(nothing())
    }

    /// Shows the person what is to be done with their files. The answer is what was.
    ///
    /// # Errors
    ///
    /// When the plugin may not have that done, or nobody waits for it on the page `page`.
    async fn plans(self: Arc<Self>, page: u64, title: String, steps: Vec<Step>) -> Result<Answer, Failure> {
        let title = plans::title(&title)?;
        let this = self.clone();
        let steps = worked(move || plans::steps(&this.files, &steps)).await?;
        let done = self
            .hears_of(page, |answer| Wish::Plan { title, steps, answer })
            .await?;
        Ok(just(json!(done)))
    }

    /// Asks something of the look, which the window of the page has that this is for.
    ///
    /// # Errors
    ///
    /// When the plugin may have nothing to do with that, or this can't be done.
    async fn look(self: Arc<Self>, ask: LookAsk) -> Result<Answer, Failure> {
        if !self.has_looks {
            let why = "nothing in \"may\" lets the plugin have to do with the `looks` of Glint";
            return Err(Failure::Refused(why.into()));
        }
        let (page, acts, changes) = (ask.page(), ask.acts(), ask.changes());
        let (reply, answer) = Reply::new();
        let asked = AskedLook { ask, answer: reply };
        if acts {
            self.in_window(page, |running| running.looks(asked))?;
        } else {
            // Nobody who looks at a file wants another look for that.
            let is_asked = self.with(page, |running| {
                let may = !changes || !running.is_unasked || !running.pressed.is_empty();
                may.then(|| running.looks(asked)).is_some()
            });
            match is_asked {
                Some(true) => {}
                Some(false) => return Err(Failure::Refused("a preview changes nothing by itself".into())),
                None => return Err(Failure::Cancelled),
            }
        }
        let answer = answer.await.ok_or(Failure::Cancelled)?;
        let answer = answer.and_then(|answer| serde_json::to_value(answer).map_err(|error| error.to_string()));
        answer.map(just).map_err(Failure::Said)
    }

    /// Does what the code wants of the person's own agents.
    fn agent(self: Arc<Self>, ask: AgentAsk) -> Doing {
        if let Err(refused) = self.agents.allows() {
            return Doing::done(Err(refused));
        }
        match ask {
            AgentAsk::Offer { page, offer } => {
                let here = self.agents.offers(page, offer);
                // Whoever closed the page meanwhile didn't find this.
                if !self.has_page(page) {
                    self.agents.closes(page);
                    return Doing::done(Err(Failure::Cancelled));
                }
                match here {
                    // Who is here is looked up again then, as one can have come meanwhile.
                    Ok(_) => Doing::work(move || Ok(just(json!(self.agents.door(page)?)))),
                    Err(failure) => Doing::done(Err(failure)),
                }
            }
            AgentAsk::Found {} => Doing::work(move || Ok(just(json!(self.agents.found())))),
            AgentAsk::Ask {
                page,
                agent,
                wish,
                goes_on,
            } => match self.asks_agent(page, &agent, wish, goes_on) {
                Ok(work) => Doing::work(move || {
                    self.agents.has_asked(agent);
                    Ok(just(json!(work)))
                }),
                Err(failure) => Doing::done(Err(failure)),
            },
            AgentAsk::Read { work } => Doing::wait(async move { Ok(just(json!(self.agents.heard(work).await?))) }),
            AgentAsk::Stop { work } => {
                self.agents.stops(work);
                Doing::done(Ok(nothing()))
            }
        }
    }

    /// Has the `agent` do what `wish` says for the page `page`. Gives its number.
    ///
    /// # Errors
    ///
    /// When the page has nothing for it, the person has pressed nothing there, or that agent can't.
    fn asks_agent(&self, page: u64, agent: &str, wish: String, goes_on: Option<String>) -> Result<u64, Failure> {
        self.agents.has_offer(page)?;
        let press = self.pressed_for_agent(page)?;
        let work = self.agents.asks((page, press), agent, wish, goes_on)?;
        // Whoever stopped the function meanwhile didn't find this.
        let goes_on = self.with(page, |running| running.pressed.iter().any(|(one, _)| *one == press));
        if goes_on == Some(true) {
            return Ok(work);
        }
        self.agents.stops(work);
        Err(Failure::Cancelled)
    }

    /// What the person says when they are asked for what `wish` makes, in the window of the page `page`. When they say
    /// nothing at all, that is a no.
    ///
    /// # Errors
    ///
    /// When nobody waits for it there.
    async fn hears_of<T: Default>(&self, page: u64, wish: impl FnOnce(Reply<T>) -> Wish) -> Result<T, Failure> {
        let (reply, answer) = Reply::new();
        let wish = wish(reply);
        self.in_window(page, |running| running.wishes(wish))?;
        Ok(answer.await.unwrap_or_default())
    }
}
