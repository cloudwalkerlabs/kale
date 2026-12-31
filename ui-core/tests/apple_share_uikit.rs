#[cfg(target_os = "ios")]
fn main() {
    use kale_ui_core::inter_app::ShareContent;
    use kale_ui_core::uikit::{__build_subject_activity_items, SubjectShareActivity};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
    use objc2_foundation::NSString;
    use objc2_ui_kit::{
        UIActivityType, UIActivityTypeMail, UIActivityTypeMessage, UIActivityViewController,
    };

    let mtm = MainThreadMarker::new().expect("UIKit requires the main thread");
    let items = __build_subject_activity_items(
        SubjectShareActivity::Mail,
        "Quarterly Update",
        &ShareContent::text("Draft body").with_url("https://kale.rs"),
    )
    .unwrap();
    let controller = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(mtm),
            &items,
            None,
        )
    };
    let source = items.objectAtIndex(0);
    // Exercise the Objective-C selector UIKit calls when a target is chosen.
    let subject = |activity: Option<&UIActivityType>| -> Retained<NSString> {
        unsafe {
            msg_send![&*source, activityViewController: &*controller, subjectForActivityType: activity]
        }
    };
    assert_eq!(
        subject(Some(unsafe { UIActivityTypeMail })).to_string(),
        "Quarterly Update"
    );
    assert_eq!(
        subject(Some(unsafe { UIActivityTypeMessage })).to_string(),
        ""
    );
    assert_eq!(subject(None).to_string(), "");
}

#[cfg(not(target_os = "ios"))]
fn main() {}
