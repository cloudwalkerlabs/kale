use super::platform::AppKit;
use crate::widgets::{FilePicker, FilePickerPlatform, PickedFile};
use block2::RcBlock;
use kale_core::{ContextKey, SetupContext, Signal};
use objc2::MainThreadMarker;
use objc2::rc::Weak;
use objc2_app_kit::{NSModalResponseCancel, NSModalResponseOK, NSOpenPanel, NSView};
use std::cell::RefCell;
use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

static PICKER_HOST: ContextKey<Weak<NSView>> = ContextKey::new();

pub(super) fn provide_host(ctx: &SetupContext, host: &NSView) {
    ctx.set_static_context(&PICKER_HOST, Weak::new(host));
}

impl FilePickerPlatform for AppKit {
    fn file_picker(ctx: &SetupContext) -> FilePicker {
        let host = ctx.use_context(&PICKER_HOST).map(|host| host.read());
        FilePicker::new(ctx, move |complete| {
            let window = host
                .as_ref()
                .and_then(Weak::load)
                .and_then(|view| view.window())
                .ok_or_else(|| io::Error::other("The file picker needs an attached window"))?;
            if window.attachedSheet().is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "The window is already presenting a sheet",
                ));
            }

            let mtm = MainThreadMarker::new().expect("file picker runs on the main thread");
            let panel = NSOpenPanel::openPanel(mtm);
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(false);
            panel.setAllowsMultipleSelection(false);

            let weak_panel = Weak::from_retained(&panel);
            let complete = RefCell::new(Some(complete));
            let block = RcBlock::new(move |response| {
                let Some(complete) = complete.take() else {
                    return;
                };
                let result = match response {
                    code if code == NSModalResponseOK => weak_panel
                        .load()
                        .and_then(|panel| panel.URL())
                        .filter(|url| url.isFileURL())
                        .map(|url| {
                            // The null-terminated filesystem representation is
                            // valid while the URL is retained.
                            let bytes = unsafe {
                                CStr::from_ptr(url.fileSystemRepresentation().as_ptr()).to_bytes()
                            };
                            let path = PathBuf::from(OsStr::from_bytes(bytes));
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            PickedFile::new(name.into_owned(), move || File::open(path))
                        })
                        .map(Some)
                        .ok_or_else(|| io::Error::other("The panel returned no file URL")),
                    code if code == NSModalResponseCancel => Ok(None),
                    _ => Err(io::Error::other("The file picker could not be presented")),
                };
                complete(result);
            });
            panel.beginSheetModalForWindow_completionHandler(&window, &block);

            // NSOpenPanel's completion can run synchronously during dismissal.
            // FilePicker clears its callback before invoking this function.
            Ok(Box::new(move || unsafe { panel.cancel(None) }))
        })
    }
}
