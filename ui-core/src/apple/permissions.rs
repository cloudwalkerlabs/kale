use crate::widgets::permission::*;
use block2::RcBlock;
use kale_core::SetupContext;
use objc2::runtime::Bool;
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_foundation::{NSBundle, NSString};
use std::sync::Mutex;

// AVFoundation authorization is app-wide, including across UIKit scenes.
thread_local! {
    static SLOT: Slot = Slot::default();
}

fn permission(ctx: &SetupContext, permission: Permission) -> PermissionHandle {
    // These are the two media types accepted by the authorization API.
    let (media, key) = match permission {
        Permission::Camera => (unsafe { AVMediaTypeVideo }, "NSCameraUsageDescription"),
        Permission::Microphone => (unsafe { AVMediaTypeAudio }, "NSMicrophoneUsageDescription"),
    };
    PermissionHandle::new(
        ctx,
        Backend {
            slot: SLOT.with(Clone::clone),
            check: Box::new(move || {
                let media = media.ok_or(PermissionError::Unsupported)?;
                match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
                    AVAuthorizationStatus::NotDetermined => Ok(Access::Promptable),
                    AVAuthorizationStatus::Authorized => {
                        Ok(Access::Decided(PermissionStatus::Granted))
                    }
                    AVAuthorizationStatus::Denied => {
                        Ok(Access::Decided(PermissionStatus::NotGranted))
                    }
                    AVAuthorizationStatus::Restricted => {
                        Ok(Access::Decided(PermissionStatus::Restricted))
                    }
                    _ => Err(PermissionError::Unsupported),
                }
            }),
            launch: Box::new(move |finish| {
                let media = media.ok_or(PermissionError::Unsupported)?;
                request(media, key, finish)
            }),
        },
    )
}

fn request(media: &AVMediaType, key: &str, finish: Completion) -> Result<(), PermissionError> {
    // AVFoundation raises an exception when a purpose string is absent.
    let description = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str(key))
        .and_then(|value| value.downcast::<NSString>().ok());
    if description.is_none_or(|text| text.to_string().trim().is_empty()) {
        return Err(PermissionError::MissingDeclaration);
    }

    // AVFoundation may invoke this block on an arbitrary queue.
    let finish = Mutex::new(Some(finish));
    let block = RcBlock::new(move |_: Bool| {
        let finish = finish.lock().unwrap().take();
        if let Some(finish) = finish {
            finish();
        }
    });
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &block) };
    Ok(())
}

#[cfg(feature = "appkit")]
impl PermissionPlatform for crate::appkit::platform::AppKit {
    fn permission(ctx: &SetupContext, kind: Permission) -> PermissionHandle {
        permission(ctx, kind)
    }
}

#[cfg(feature = "uikit")]
impl PermissionPlatform for crate::uikit::platform::UIKit {
    fn permission(ctx: &SetupContext, kind: Permission) -> PermissionHandle {
        permission(ctx, kind)
    }
}
