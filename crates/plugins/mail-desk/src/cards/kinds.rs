//! What can be known of a contact, and what it is called.

use glint_plugin::say;

/// What is known of a contact, in the order in which a page and a table show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[expect(missing_docs, reason = "each is called what it is")]
pub enum Kind {
    Company,
    Department,
    Job,
    Mobile,
    WorkPhone,
    HomePhone,
    Phone,
    Fax,
    WorkMail,
    HomeMail,
    Mail,
    WorkAddress,
    HomeAddress,
    Address,
    Birthday,
    Anniversary,
    Website,
    Chat,
    Nickname,
    Groups,
}

impl Kind {
    /// All of them.
    pub const ALL: [Self; 20] = [
        Self::Company,
        Self::Department,
        Self::Job,
        Self::Mobile,
        Self::WorkPhone,
        Self::HomePhone,
        Self::Phone,
        Self::Fax,
        Self::WorkMail,
        Self::HomeMail,
        Self::Mail,
        Self::WorkAddress,
        Self::HomeAddress,
        Self::Address,
        Self::Birthday,
        Self::Anniversary,
        Self::Website,
        Self::Chat,
        Self::Nickname,
        Self::Groups,
    ];

    /// What it is called.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Company => say!("Company"),
            Self::Department => say!("Department"),
            Self::Job => say!("Job"),
            Self::Mobile => say!("Mobile phone"),
            Self::WorkPhone => say!("Work phone"),
            Self::HomePhone => say!("Home phone"),
            Self::Phone => say!("Phone"),
            Self::Fax => say!("Fax"),
            Self::WorkMail => say!("Work mail"),
            Self::HomeMail => say!("Home mail"),
            Self::Mail => say!("Mail"),
            Self::WorkAddress => say!("Work address"),
            Self::HomeAddress => say!("Home address"),
            Self::Address => say!("Address"),
            Self::Birthday => say!("Birthday"),
            Self::Anniversary => say!("Anniversary"),
            Self::Website => say!("Website"),
            Self::Chat => say!("Chat"),
            Self::Nickname => say!("Nickname"),
            Self::Groups => say!("Groups"),
        }
    }

    /// Whether it is a number to call.
    #[must_use]
    pub const fn is_phone(self) -> bool {
        matches!(self, Self::Mobile | Self::WorkPhone | Self::HomePhone | Self::Phone)
    }

    /// Whether it is an address for mail.
    #[must_use]
    pub const fn is_mail(self) -> bool {
        matches!(self, Self::WorkMail | Self::HomeMail | Self::Mail)
    }

    /// Whether it is a day.
    #[must_use]
    pub const fn is_day(self) -> bool {
        matches!(self, Self::Birthday | Self::Anniversary)
    }
}
