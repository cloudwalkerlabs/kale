use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use kale_core::{SetupContext, Signal};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::UIElement;
use std::rc::Rc;

impl NativeAccessibility for UIElement {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            let label = if a11y.hidden {
                ""
            } else {
                a11y.label.as_deref().unwrap_or("")
            };
            super::ignore_error(AutomationProperties::SetName(&view, &super::hstring(label)));
            let hint = if a11y.hidden {
                ""
            } else {
                a11y.hint.as_deref().unwrap_or("")
            };
            super::ignore_error(AutomationProperties::SetHelpText(
                &view,
                &super::hstring(hint),
            ));
            let control_type = match a11y.role {
                Some(AccessibilityRole::Button) => "button",
                Some(AccessibilityRole::Header) => "heading",
                Some(AccessibilityRole::Image) => "image",
                Some(AccessibilityRole::Link) => "link",
                Some(AccessibilityRole::StaticText) => "text",
                Some(AccessibilityRole::SearchField) => "search",
                Some(AccessibilityRole::Summary) => "summary",
                None => "",
            };
            super::ignore_error(AutomationProperties::SetLocalizedControlType(
                &view,
                &super::hstring(control_type),
            ));
            let level = if a11y.role == Some(AccessibilityRole::Header) {
                1
            } else {
                0
            };
            super::ignore_error(AutomationProperties::SetLevel(&view, level));
        });
    }

    fn bind_tooltip(ctx: &SetupContext, view: Self, value: Rc<dyn Signal<Value = String>>) {
        use naui_winui3::Microsoft::UI::Xaml::Controls::ToolTipService;
        use windows::Foundation::PropertyValue;

        ctx.create_effect(move |_, previous: Option<String>| {
            let text = value.read();
            if previous.as_deref() != Some(text.as_str()) {
                if text.is_empty() {
                    if let Ok(prop) = ToolTipService::ToolTipProperty() {
                        super::ignore_error(view.ClearValue(&prop));
                    }
                } else if let Ok(tip) = PropertyValue::CreateString(&super::hstring(&text)) {
                    super::ignore_error(ToolTipService::SetToolTip(&view, &tip));
                }
            }
            text
        });
    }
}

// The current naui-winui3 projection omits Microsoft.UI.Xaml.Automation.Peers.
// This subset uses the interface IDs and vtable order in Microsoft.UI.Xaml.winmd.
mod peers {
    use std::ffi::c_void;
    use windows_core::{HRESULT, IInspectable_Vtbl, RuntimeName, imp::define_interface};

    pub struct FrameworkElementAutomationPeer;

    impl RuntimeName for FrameworkElementAutomationPeer {
        const NAME: &'static str =
            "Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer";
    }

    define_interface!(
        FrameworkElementAutomationPeerStatics,
        FrameworkElementAutomationPeerStaticsVtable,
        0x081f6fbe_6500_528a_a506_f5a4d41ddf6c
    );
    #[repr(C)]
    pub struct FrameworkElementAutomationPeerStaticsVtable {
        base: IInspectable_Vtbl,
        from_element: usize,
        pub create_peer_for_element:
            unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
    }

    define_interface!(
        AutomationPeer,
        AutomationPeerVtable,
        0xe51d3e4e_34f0_568c_999f_6277e2afe6d7
    );
    #[repr(C)]
    pub struct AutomationPeerVtable {
        base: IInspectable_Vtbl,
        preceding_methods: [usize; 51],
        pub raise_notification_event:
            unsafe extern "system" fn(*mut c_void, i32, i32, *mut c_void, *mut c_void) -> HRESULT,
    }

    pub const OTHER: i32 = 4;
    pub const CURRENT_THEN_MOST_RECENT: i32 = 4;
}

pub(super) fn announce(view: &UIElement, text: &str) -> windows_core::Result<()> {
    use peers::{
        AutomationPeer, CURRENT_THEN_MOST_RECENT, FrameworkElementAutomationPeer,
        FrameworkElementAutomationPeerStatics, OTHER,
    };
    use windows_core::{Interface, factory};

    let statics =
        factory::<FrameworkElementAutomationPeer, FrameworkElementAutomationPeerStatics>()?;
    let mut peer = std::ptr::null_mut();
    let message = super::hstring(text);
    let activity = super::hstring("Kale.Status");
    // CreatePeerForElement returns an owned IAutomationPeer pointer when the
    // element supports automation. Both strings live through the synchronous call.
    unsafe {
        (statics.vtable().create_peer_for_element)(statics.as_raw(), view.as_raw(), &mut peer)
            .ok()?;
        if !peer.is_null() {
            let peer = AutomationPeer::from_raw(peer);
            (peer.vtable().raise_notification_event)(
                peer.as_raw(),
                OTHER,
                CURRENT_THEN_MOST_RECENT,
                std::mem::transmute_copy(&message),
                std::mem::transmute_copy(&activity),
            )
            .ok()?;
        }
    }
    Ok(())
}
