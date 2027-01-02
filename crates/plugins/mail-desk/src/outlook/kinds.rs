//! What Outlook saves as a message and is none: appointments, contacts, tasks, and reports on what became of a mail.

use super::properties::{Kept, Properties, of_message};
use crate::bytes::names::visible;
use crate::cards::days::own_moment;
use glint_plugin::fault::Done;
use glint_plugin::format::{self, Clock};
use glint_plugin::{js, say};

/// Something that is known of it, and what that is.
type Fact = (String, String);

/// What is read of it besides.
#[derive(Clone, Copy)]
enum More {
    Nothing,
    Appointment,
    Contact,
    Task,
}

/// What it is by the name that Outlook has for it, which goes on behind that. The longer names are first.
fn kind_of(name: &str) -> Option<(String, More)> {
    /// How the name begins, what it is called, and what more there is of it.
    type Kind = (&'static str, fn() -> String, More);
    let kinds: [Kind; 15] = [
        (
            "report.ipm.note.ndr",
            || say!("Report that a message could not be delivered"),
            More::Nothing,
        ),
        (
            "report.ipm.note.dr",
            || say!("Report that a message was delivered"),
            More::Nothing,
        ),
        (
            "report.ipm.note.ipnrn",
            || say!("Report that a message was read"),
            More::Nothing,
        ),
        (
            "report.ipm.note.ipnnrn",
            || say!("Report that a message was deleted without being read"),
            More::Nothing,
        ),
        (
            "ipm.schedule.meeting.canceled",
            || say!("Canceled meeting"),
            More::Appointment,
        ),
        (
            "ipm.schedule.meeting.resp.pos",
            || say!("Accepted invitation"),
            More::Appointment,
        ),
        (
            "ipm.schedule.meeting.resp.neg",
            || say!("Declined invitation"),
            More::Appointment,
        ),
        (
            "ipm.schedule.meeting.resp.tent",
            || say!("Invitation accepted for now"),
            More::Appointment,
        ),
        ("ipm.schedule.meeting", || say!("Invitation"), More::Appointment),
        ("ipm.appointment", || say!("Appointment"), More::Appointment),
        ("ipm.contact", || say!("Contact"), More::Contact),
        ("ipm.distlist", || say!("List of contacts"), More::Nothing),
        ("ipm.task", || say!("Task"), More::Task),
        ("ipm.stickynote", || say!("Note"), More::Nothing),
        ("ipm.activity", || say!("Journal entry"), More::Nothing),
    ];
    let found = kinds.into_iter().find(|(start, ..)| name.starts_with(start));
    found.map(|(_, said, more)| (said(), more))
}

/// What the message is if it is no mail, and what it says besides.
pub async fn about_kind(kept: &Kept) -> Done<(Option<String>, Vec<Fact>)> {
    let own = kept.properties().words(of_message::KIND).await?.to_lowercase();
    let Some((kind, more)) = kind_of(&own) else {
        return Ok((None, Vec::new()));
    };
    let facts = match more {
        More::Nothing => Vec::new(),
        More::Appointment => about_appointment(kept).await?,
        More::Contact => about_contact(kept).await?,
        More::Task => about_task(kept).await?,
    };
    let facts = facts.into_iter().map(|(name, value)| (name, visible(&value)));
    Ok((Some(kind), facts.filter(|(_, value)| !value.is_empty()).collect()))
}

/// The sets that properties have their numbers in (MS-OXPROPS 1.3.2), by the start of their names.
const APPOINTMENT: u32 = 0x0006_2002;
const TASK: u32 = 0x0006_2003;
const CONTACT: u32 = 0x0006_2004;

async fn about_appointment(kept: &Kept) -> Done<Vec<Fact>> {
    let properties = kept.properties();
    let (begin, end) = (
        kept.named(APPOINTMENT, 0x820d).await?,
        kept.named(APPOINTMENT, 0x820e).await?,
    );
    let (is_whole_day, place) = (
        kept.named(APPOINTMENT, 0x8215).await?,
        kept.named(APPOINTMENT, 0x8208).await?,
    );
    let is_day = properties
        .number(is_whole_day)
        .is_some_and(|is| is != 0.0 && !is.is_nan());
    let clock = if is_day { Clock::None } else { Clock::Minutes };
    Ok(vec![
        (say!("Begins"), date_in(properties.number(begin), clock)),
        (say!("Ends"), date_in(properties.number(end), clock)),
        (say!("Place"), properties.words(place).await?),
    ])
}

async fn about_task(kept: &Kept) -> Done<Vec<Fact>> {
    let properties = kept.properties();
    let (begin, due) = (kept.named(TASK, 0x8104).await?, kept.named(TASK, 0x8105).await?);
    let done = kept.named(TASK, 0x8102).await?;
    let percent = |part: f64| say!("{n} percent", n = js::round(part * 100.0));
    Ok(vec![
        (say!("Begins"), day_in(properties.number(begin))),
        (say!("Due"), day_in(properties.number(due))),
        (say!("Done"), properties.number(done).map(percent).unwrap_or_default()),
    ])
}

async fn about_contact(kept: &Kept) -> Done<Vec<Fact>> {
    let properties = kept.properties();
    let mut mails = Vec::new();
    for id in [0x8083, 0x8093, 0x80a3] {
        mails.push(own(kept, properties, id).await?);
    }
    mails.retain(|mail| !mail.is_empty());
    Ok(vec![
        (say!("Name"), properties.words(0x3001).await?),
        (say!("Company"), properties.words(0x3a16).await?),
        (say!("Job"), properties.words(0x3a17).await?),
        (say!("Mail"), format::list(mails)),
        (say!("Work phone"), properties.words(0x3a08).await?),
        (say!("Mobile phone"), properties.words(0x3a1c).await?),
        (say!("Home phone"), properties.words(0x3a09).await?),
        (say!("Birthday"), date_in(properties.number(0x3a42), Clock::None)),
        (say!("Work address"), own(kept, properties, 0x801b).await?),
        (say!("Home address"), own(kept, properties, 0x801a).await?),
    ])
}

/// A text that only contacts have.
async fn own(kept: &Kept, properties: &Properties, id: u32) -> Done<String> {
    properties.words(kept.named(CONTACT, id).await?).await
}

fn date_in(moment: Option<f64>, clock: Clock) -> String {
    moment.map(|moment| format::date(moment, clock)).unwrap_or_default()
}

/// The day of a task. Outlook writes its midnight as if everybody's clock showed UTC.
fn day_in(midnight: Option<f64>) -> String {
    date_in(midnight.map(own_moment), Clock::None)
}
