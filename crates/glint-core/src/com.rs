//! COM for the threads that call it.

use std::sync::Once;

/// Lets the calling thread use COM in the process's multithreaded apartment.
///
/// The apartment is made the first time and kept for the rest of the run (`CoIncrementMTAUsage`), so a thread that
/// never joins an apartment of its own uses it as the implicit MTA. A thread already in a single-threaded apartment
/// stays in it.
pub fn mta() {
    static MADE: Once = Once::new();
    MADE.call_once(|| {
        // It fails only when COM can't start at all, and then every COM call says so itself.
        let _ = windows::core::init_mta();
    });
}

#[cfg(test)]
mod tests {
    use super::mta;
    use windows::Win32::System::Com::{APTTYPE, APTTYPE_MTA, APTTYPEQUALIFIER, CoGetApartmentType};

    #[test]
    fn a_thread_that_joined_nothing_is_in_the_implicit_mta() {
        mta();
        let kind = std::thread::spawn(|| {
            let (mut kind, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
            // SAFETY: two locals the call writes.
            unsafe { CoGetApartmentType(&raw mut kind, &raw mut qualifier) }.map(|()| kind)
        })
        .join()
        .expect("the thread finishes");
        assert_eq!(kind.map_err(|e| e.code()), Ok(APTTYPE_MTA));
    }
}
