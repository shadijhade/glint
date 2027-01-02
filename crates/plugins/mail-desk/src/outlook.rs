//! What Outlook keeps of its messages: in files of their own (`.msg`), and in the "winmail.dat" that it sends to others.

pub mod compound;
pub mod kinds;
pub mod message;
pub mod msg;
pub mod packed;
pub mod properties;
pub mod rtf;
pub mod tnef;
