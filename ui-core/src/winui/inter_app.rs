use super::hstring;
use super::notifications_bindings::AppInstance;
use crate::inter_app::*;
use futures::channel::oneshot;
use kale_core::SetupContext;
use std::sync::Mutex;
use windows::ApplicationModel::Activation::{ActivationKind, ProtocolActivatedEventArgs};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::{TypedEventHandler, Uri};
use windows::System::Launcher;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows_core::{HSTRING, Interface};
use windows_future::AsyncOperationCompletedHandler;

pub(super) fn install(ctx: &SetupContext) {
    let events = ActivationEvents::new();
    collect_launch_urls(&events.sender);
    ExternalApps::install(ctx, Windows, events);
}

fn collect_launch_urls(sender: &ActivationSender) {
    if let Ok(launch) = AppInstance::GetCurrent().and_then(|app| app.GetActivatedEventArgs())
        && let Ok(data) = launch.Data()
        && let Ok(protocol) = data.cast::<ProtocolActivatedEventArgs>()
        && protocol.Kind() == Ok(ActivationKind::Protocol)
        && let Ok(uri) = protocol.Uri().and_then(|uri| uri.AbsoluteUri())
    {
        sender.open_url(uri.to_string());
        return;
    }
    // Unpackaged desktop apps invoked via a registered custom URI scheme pass
    // the URI as a command-line argument (e.g. `my_app.exe "kale-demo://..."`).
    for arg in std::env::args_os().skip(1) {
        if let Some(arg) = arg.to_str()
            && !std::path::Path::new(arg.trim()).has_root()
        {
            sender.open_url(arg);
        }
    }
}

struct Windows;

impl Backend for Windows {
    fn open_url(&self, url: String) -> Task<bool> {
        Box::pin(async move {
            let uri = Uri::CreateUri(&hstring(&url)).map_err(|_| InterAppError::InvalidUrl(url))?;
            let op = Launcher::LaunchUriAsync(&uri)
                .map_err(|err| InterAppError::Native(err.to_string()))?;
            let (sender, receiver) = oneshot::channel();
            let sender = Mutex::new(Some(sender));
            let handler = AsyncOperationCompletedHandler::new(move |info, _status| {
                let result = info
                    .as_ref()
                    .and_then(|op| op.GetResults().ok())
                    .ok_or_else(|| InterAppError::Native("LaunchUriAsync failed".into()));
                if let Some(sender) = sender.lock().unwrap().take() {
                    let _ = sender.send(result);
                }
                Ok(())
            });
            op.SetCompleted(&handler)
                .map_err(|err| InterAppError::Native(err.to_string()))?;
            receiver.await.map_err(|_| InterAppError::Unavailable)?
        })
    }

    fn share(&self, content: ShareContent) -> Task<ShareOutcome> {
        Box::pin(async move {
            let hwnd = unsafe {
                let active = GetActiveWindow();
                if active.0.is_null() {
                    GetForegroundWindow()
                } else {
                    active
                }
            };
            if hwnd.0.is_null() {
                return Err(InterAppError::Unavailable);
            }
            let interop: IDataTransferManagerInterop =
                windows_core::factory::<DataTransferManager, IDataTransferManagerInterop>()
                    .map_err(|err| InterAppError::Native(err.to_string()))?;
            let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd) }
                .map_err(|err| InterAppError::Native(err.to_string()))?;

            let payload = content;
            let token_slot = std::sync::Arc::new(Mutex::new(None::<i64>));
            let token_for_cb = token_slot.clone();
            let handler = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
                move |sender, args| {
                    if let Some(args) = args.as_ref()
                        && let Ok(request) = args.Request()
                        && let Ok(data) = request.Data()
                    {
                        if let Ok(props) = data.Properties() {
                            let title = payload.title.as_deref().unwrap_or("Share");
                            let _ = props.SetTitle(&HSTRING::from(title));
                        }
                        if let Some(text) = payload.text.as_deref() {
                            let _ = data.SetText(&HSTRING::from(text));
                        }
                        if let Some(url) = payload.url.as_deref()
                            && let Ok(uri) = Uri::CreateUri(&HSTRING::from(url))
                        {
                            let _ = data.SetWebLink(&uri);
                        }
                    }
                    if let Some(manager) = sender.as_ref()
                        && let Some(token) = token_for_cb.lock().unwrap().take()
                    {
                        let _ = manager.RemoveDataRequested(token);
                    }
                    Ok(())
                },
            );
            let token = manager
                .DataRequested(&handler)
                .map_err(|err| InterAppError::Native(err.to_string()))?;
            *token_slot.lock().unwrap() = Some(token);
            if let Err(err) = unsafe { interop.ShowShareUIForWindow(hwnd) } {
                let _ = manager.RemoveDataRequested(token);
                return Err(InterAppError::Native(err.to_string()));
            }
            Ok(ShareOutcome::Dispatched)
        })
    }
}
