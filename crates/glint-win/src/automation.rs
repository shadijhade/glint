//! Another program's window as its program describes it to assistive technology, for what is drawn in it without windows
//! of its own. Nothing is loaded into the program.

use crate::error::{CallError, Named};
use crate::window::Hwnd;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::time::Duration;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationLegacyIAccessiblePattern,
    IUIAutomationTogglePattern, IUIAutomationTreeWalker, ToggleState_On, TreeScope_Subtree, UIA_AutomationIdPropertyId,
    UIA_IsEnabledPropertyId, UIA_LegacyIAccessiblePatternId, UIA_NamePropertyId, UIA_TogglePatternId,
};
use windows::core::{BOOL, BSTR, create_instance};

/// How long another program has to answer a question about its window. The tests ask while the PC runs many others.
pub(crate) const ANSWER: Duration = Duration::from_secs(if cfg!(test) { 20 } else { 1 });
/// The most things looked at in one part of a window.
pub(crate) const MOST_PARTS: usize = 200;
/// The most things read of a whole window.
const MOST_IN_ALL: usize = 2000;

/// Reads what another program's windows say to assistive technology, where they have no windows for it.
pub(crate) struct Reader {
    pub(crate) automation: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
}

impl Reader {
    /// # Errors
    ///
    /// When Windows can't start reading.
    pub(crate) fn new() -> Result<Self, CallError> {
        crate::com::mta();
        let automation: IUIAutomation2 = create_instance(&CUIAutomation8).named("CoCreateInstance")?;
        let answer = u32::try_from(ANSWER.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: methods of the reader made above, given numbers.
        unsafe {
            automation
                .SetConnectionTimeout(answer)
                .named("IUIAutomation2::SetConnectionTimeout")?;
            automation
                .SetTransactionTimeout(answer)
                .named("IUIAutomation2::SetTransactionTimeout")?;
        }
        // SAFETY: as above.
        let walker = unsafe { automation.RawViewWalker() }.named("IUIAutomation::RawViewWalker")?;
        Ok(Self { automation, walker })
    }

    /// What `window` says.
    ///
    /// # Errors
    ///
    /// When the window has gone, or its program doesn't answer.
    pub(crate) fn at(&self, window: Hwnd) -> Result<IUIAutomationElement, CallError> {
        // SAFETY: a method of the reader this holds. Windows checks the handle.
        unsafe { self.automation.ElementFromHandle(window.get()) }.named("IUIAutomation::ElementFromHandle")
    }

    /// The parts right below `of`, as many as answer.
    pub(crate) fn children(&self, of: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        // SAFETY: methods of the walker this holds, given the elements it and the reader gave. Past the last part they
        // fail, as they give no element then.
        let first = unsafe { self.walker.GetFirstChildElement(of) }.ok();
        std::iter::successors(first, |part| {
            // SAFETY: as above.
            unsafe { self.walker.GetNextSiblingElement(part) }.ok()
        })
        .take(MOST_PARTS)
        .collect()
    }

    /// Every part of `window`, each above those in it, asked for in one question.
    ///
    /// # Errors
    ///
    /// When the window has gone, or its program doesn't answer.
    pub(crate) fn whole(&self, window: Hwnd) -> Result<Vec<Part>, CallError> {
        // SAFETY: methods of the reader this holds and of what it gives, which carry numbers and each other.
        let asked = || unsafe {
            let asked = self.automation.CreateCacheRequest()?;
            for property in [UIA_AutomationIdPropertyId, UIA_NamePropertyId, UIA_IsEnabledPropertyId] {
                asked.AddProperty(property)?;
            }
            asked.SetTreeScope(TreeScope_Subtree)?;
            asked.SetTreeFilter(&self.automation.RawViewCondition()?)?;
            // Windows checks the handle.
            self.automation.ElementFromHandleBuildCache(window.get(), &asked)
        };
        let root = asked().named("IUIAutomation::ElementFromHandleBuildCache")?;
        let mut parts = Vec::new();
        push_with_children(root, &mut parts);
        Ok(parts)
    }

    /// The part right below `of` that the program calls `id`.
    pub(crate) fn child(&self, of: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
        self.children(of).into_iter().find(|part| id_of(part) == id)
    }
}

/// What the program calls `part`, for other programs to find it. Empty when the program doesn't answer.
pub(crate) fn id_of(part: &IUIAutomationElement) -> BSTR {
    // SAFETY: a method of an element the reader gave.
    unsafe { part.CurrentAutomationId() }.unwrap_or_default()
}

/// What `part` is called for people. Empty when the program doesn't answer.
pub(crate) fn name_of(part: &IUIAutomationElement) -> OsString {
    // SAFETY: a method of an element the reader gave.
    let name = unsafe { part.CurrentName() }.unwrap_or_default();
    OsString::from_wide(&name)
}

/// The window of `part`, when it has one of its own.
pub(crate) fn window_of(part: &IUIAutomationElement) -> Option<Hwnd> {
    // SAFETY: a method of an element the reader gave.
    let window = unsafe { part.CurrentNativeWindowHandle() }.ok()?;
    (!window.0.is_null()).then(|| window.into())
}

/// A part of a window as it was when all of the window was read ([`Reader::whole`]).
pub(crate) struct Part(IUIAutomationElement);

impl Part {
    /// What the program calls it, for other programs to find it. Empty for one that isn't Unicode.
    pub(crate) fn id(&self) -> String {
        // SAFETY: a method of an element that was asked for with this property.
        let id = unsafe { self.0.CachedAutomationId() }.unwrap_or_default();
        OsString::from_wide(&id).into_string().unwrap_or_default()
    }

    /// What it is called for people.
    pub(crate) fn name(&self) -> OsString {
        // SAFETY: as above.
        let name = unsafe { self.0.CachedName() }.unwrap_or_default();
        OsString::from_wide(&name)
    }

    /// Whether it can be used.
    pub(crate) fn is_enabled(&self) -> bool {
        // SAFETY: as above.
        unsafe { self.0.CachedIsEnabled() }.is_ok_and(BOOL::as_bool)
    }

    /// Does what a click on it does.
    ///
    /// # Errors
    ///
    /// When it has gone, nothing comes of a click on it, or the program doesn't answer.
    pub(crate) fn press(&self) -> Result<(), CallError> {
        // SAFETY: methods of an element the reader gave, and of what that gives.
        unsafe {
            let element: IUIAutomationLegacyIAccessiblePattern = self
                .0
                .GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId)
                .named("IUIAutomationElement::GetCurrentPatternAs")?;
            element
                .DoDefaultAction()
                .named("IUIAutomationLegacyIAccessiblePattern::DoDefaultAction")
        }
    }

    /// Whether the box has its tick at this moment.
    ///
    /// # Errors
    ///
    /// When it has gone, it is nothing to tick, or the program doesn't answer.
    pub(crate) fn is_ticked(&self) -> Result<bool, CallError> {
        // SAFETY: methods of an element the reader gave, and of what that gives.
        let state = unsafe {
            let element: IUIAutomationTogglePattern = self
                .0
                .GetCurrentPatternAs(UIA_TogglePatternId)
                .named("IUIAutomationElement::GetCurrentPatternAs")?;
            element
                .CurrentToggleState()
                .named("IUIAutomationTogglePattern::CurrentToggleState")?
        };
        Ok(state == ToggleState_On)
    }
}

/// Adds `part` to `all`, and what is in it after it.
fn push_with_children(part: IUIAutomationElement, all: &mut Vec<Part>) {
    if all.len() >= MOST_IN_ALL {
        return;
    }
    // SAFETY: methods of an element that was read with all that is in it, and of what that gives. An element without any
    // gives no list, which is an error.
    let children: Vec<IUIAutomationElement> = unsafe { part.GetCachedChildren() }
        .and_then(|children| {
            // SAFETY: as above.
            let count = unsafe { children.Length() }?;
            // SAFETY: as above.
            (0..count).map(|at| unsafe { children.GetElement(at) }).collect()
        })
        .unwrap_or_default();
    all.push(Part(part));
    for child in children {
        push_with_children(child, all);
    }
}
