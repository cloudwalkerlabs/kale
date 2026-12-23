use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use gtk4::prelude::*;
use kale_core::{SetupContext, Signal};
use std::rc::Rc;

impl NativeAccessibility for gtk4::Widget {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            if let Some(label) = a11y.label.as_deref() {
                view.update_property(&[gtk4::accessible::Property::Label(label)]);
            } else {
                view.reset_property(gtk4::AccessibleProperty::Label);
            }
            if let Some(hint) = a11y.hint.as_deref() {
                view.update_property(&[gtk4::accessible::Property::Description(hint)]);
            } else {
                view.reset_property(gtk4::AccessibleProperty::Description);
            }
            if let Some(role) = a11y.role {
                let desc = match role {
                    AccessibilityRole::Button => "button",
                    AccessibilityRole::Header => "heading",
                    AccessibilityRole::Image => "image",
                    AccessibilityRole::Link => "link",
                    AccessibilityRole::StaticText => "text",
                    AccessibilityRole::SearchField => "search",
                    AccessibilityRole::Summary => "summary",
                };
                view.update_property(&[gtk4::accessible::Property::RoleDescription(desc)]);
            } else {
                view.reset_property(gtk4::AccessibleProperty::RoleDescription);
            }
            view.update_state(&[gtk4::accessible::State::Hidden(a11y.hidden)]);
        });
    }

    fn bind_tooltip(ctx: &SetupContext, view: Self, value: Rc<dyn Signal<Value = String>>) {
        ctx.create_effect(move |_, previous: Option<String>| {
            let text = value.read();
            if previous.as_deref() != Some(text.as_str()) {
                let tip = (!text.is_empty()).then_some(text.as_str());
                view.set_tooltip_text(tip);
            }
            text
        });
    }
}

pub(super) fn announce(widget: &gtk4::Widget, text: &str) {
    use glib::translate::ToGlibPtr;
    use std::ffi::{CString, c_char, c_int};
    use std::sync::OnceLock;

    type Announce = unsafe extern "C" fn(*mut gtk4::ffi::GtkAccessible, *const c_char, c_int);
    static ANNOUNCE: OnceLock<Option<Announce>> = OnceLock::new();
    // GTK 4.14 added this entry point. The backend still links with GTK 4.12.
    let announce = ANNOUNCE.get_or_init(|| unsafe {
        let symbol = libc::dlsym(libc::RTLD_DEFAULT, c"gtk_accessible_announce".as_ptr());
        (!symbol.is_null()).then(|| std::mem::transmute::<*mut std::ffi::c_void, Announce>(symbol))
    });
    if let (Some(announce), Ok(text)) = (announce, CString::new(text)) {
        let accessible = widget.upcast_ref::<gtk4::Accessible>();
        // GtkAccessibleAnnouncementPriority: LOW queues speech politely.
        unsafe { announce(accessible.to_glib_none().0, text.as_ptr(), 0) };
    }
}
