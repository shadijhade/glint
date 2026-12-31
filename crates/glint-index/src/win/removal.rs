//! Being asked by Windows before a device is taken out, while there is still time to let go of it, and told what became of
//! it.

use super::{Handle, os_error};
use std::ffi::c_void;
use std::io;
use std::sync::Arc;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_MapCrToWin32Err, CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE, CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED,
    CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE, CM_NOTIFY_ACTION_DEVICEREMOVEPENDING, CM_NOTIFY_EVENT_DATA,
    CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_1, CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_SUCCESS, WIN32_ERROR};

/// What Windows says of a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    /// It is to be taken out. Windows waits for the call to return, and any handle on the device that is still open then
    /// keeps it here.
    Asked,
    /// It stayed after all, or it is gone.
    Over,
}

/// What is called with what Windows says.
type Told = Box<dyn Fn(Removal) + Send + Sync>;

/// Has a function called each time Windows is about to take a device out, and when that is over, until this drops. Windows
/// tells how it went only to a notice that is still there.
pub(crate) struct RemovalNotice {
    registration: HCMNOTIFICATION,
    /// Windows gives its address with each call.
    told: Arc<Told>,
}

// SAFETY: a registration is a number that is good on every thread of the process, and all this value does to it is end
// it, once, when it drops.
unsafe impl Send for RemovalNotice {}

impl RemovalNotice {
    /// Calls `told`, on a thread of Windows' own, with what Windows says of the device that `device` is open on.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take the registration, as for a handle that is on no device.
    pub(crate) fn new(device: &Handle, told: impl Fn(Removal) + Send + Sync + 'static) -> io::Result<RemovalNotice> {
        let told: Arc<Told> = Arc::new(Box::new(told));
        let filter = CM_NOTIFY_FILTER {
            cbSize: crate::num::size_u32::<CM_NOTIFY_FILTER>(),
            Flags: 0,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
            Reserved: 0,
            u: CM_NOTIFY_FILTER_0 {
                DeviceHandle: CM_NOTIFY_FILTER_0_1 { hTarget: device.raw() },
            },
        };
        let mut registration = HCMNOTIFICATION::default();
        // SAFETY: the filter and `registration` are locals, the filter names the member of its union that its type goes
        // with, and `device` is open during the call. The context is what `called` takes it for, and lives until the
        // registration has ended (`drop`).
        let result = unsafe {
            CM_Register_Notification(
                &raw const filter,
                Some(Arc::as_ptr(&told).cast()),
                Some(called),
                &raw mut registration,
            )
        };
        if result != CR_SUCCESS {
            // SAFETY: both go by value, and the second is given back for an answer that has no code of its own.
            let code = unsafe { CM_MapCrToWin32Err(result, ERROR_GEN_FAILURE.0) };
            return Err(os_error(windows::core::Error::from(WIN32_ERROR(code))));
        }
        Ok(RemovalNotice { registration, told })
    }
}

/// Windows' call for each thing that happens to the device.
///
/// # Safety
///
/// `context` is the address of a [`Told`] that lives as long as the call.
unsafe extern "system" fn called(
    _registration: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    _data: *const CM_NOTIFY_EVENT_DATA,
    _length: u32,
) -> u32 {
    let said = match action {
        CM_NOTIFY_ACTION_DEVICEQUERYREMOVE => Removal::Asked,
        CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED
        | CM_NOTIFY_ACTION_DEVICEREMOVEPENDING
        | CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE => Removal::Over,
        _ => return ERROR_SUCCESS.0,
    };
    // SAFETY: by this function's contract.
    let told = unsafe { &*context.cast::<Told>() };
    told(said);
    ERROR_SUCCESS.0
}

impl Drop for RemovalNotice {
    /// Waits for a call that is going on.
    fn drop(&mut self) {
        // SAFETY: the registration is this value's own and ends once, here.
        if unsafe { CM_Unregister_Notification(self.registration) } != CR_SUCCESS {
            // Windows may still call, so what it calls stays.
            std::mem::forget(self.told.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::SyncHandle;
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Without rights to its data, for which a volume opens to every account.
    fn system_volume() -> SyncHandle {
        let drive = std::env::var("SystemDrive").expect("SystemDrive is set");
        SyncHandle::open(format!(r"\\.\{drive}"), 0, 0).expect("the volume opens")
    }

    #[test]
    fn a_volume_that_stays_is_never_asked_about() {
        let calls = Arc::new(AtomicU32::new(0));
        let count = calls.clone();
        let volume = system_volume();
        let notice = RemovalNotice::new(&volume, move |_| {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .expect("Windows takes the registration");
        // It outlives the handle that it was made with, as it does when the drive is let go.
        drop(volume);
        drop(notice);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(Arc::strong_count(&calls), 1, "what was to be called is gone");
    }

    #[test]
    fn the_question_before_a_removal_and_its_end_are_told() {
        use windows::Win32::Devices::DeviceAndDriverInstallation::CM_NOTIFY_ACTION_DEVICECUSTOMEVENT;
        let said = Arc::new(Mutex::new(Vec::new()));
        let heard = said.clone();
        let told: Told = Box::new(move |removal| heard.lock().unwrap().push(removal));
        let of = |action| {
            let context = (&raw const told).cast();
            // SAFETY: the context is a `Told` that outlives the call.
            let answer = unsafe { called(HCMNOTIFICATION::default(), context, action, std::ptr::null(), 0) };
            assert_eq!(answer, 0, "it never says no");
            std::mem::take(&mut *said.lock().unwrap())
        };
        assert_eq!(of(CM_NOTIFY_ACTION_DEVICECUSTOMEVENT), []);
        assert_eq!(of(CM_NOTIFY_ACTION_DEVICEQUERYREMOVE), [Removal::Asked]);
        assert_eq!(of(CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED), [Removal::Over]);
        assert_eq!(of(CM_NOTIFY_ACTION_DEVICEREMOVEPENDING), [Removal::Over]);
        assert_eq!(of(CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE), [Removal::Over]);
    }
}
