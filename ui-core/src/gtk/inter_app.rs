use crate::inter_app::*;
use gtk4::{gio, prelude::*};

pub(super) fn register(app: &gtk4::Application) -> ActivationEvents {
    let events = ActivationEvents::new();
    let sender = events.sender.clone();
    app.connect_open(move |app, files, _hint| {
        for file in files {
            sender.open_url(file.uri().as_str());
        }
        app.activate();
        if let Some(window) = app
            .active_window()
            .or_else(|| app.windows().into_iter().next())
        {
            window.present();
        }
    });
    events
}

pub(super) struct Gtk(pub gtk4::Application);

impl Backend for Gtk {
    fn open_url(&self, url: String) -> Task<bool> {
        let app = self.0.clone();
        Box::pin(async move {
            let parent = app
                .active_window()
                .or_else(|| app.windows().into_iter().next());
            let launcher = gtk4::UriLauncher::new(&url);
            match launcher.launch_future(parent.as_ref()).await {
                Ok(()) => Ok(true),
                Err(error) => {
                    if let Some(io_err) = error.kind::<gio::IOErrorEnum>()
                        && matches!(
                            io_err,
                            gio::IOErrorEnum::NotFound
                                | gio::IOErrorEnum::NotSupported
                                | gio::IOErrorEnum::Cancelled
                        )
                    {
                        return Ok(false);
                    }
                    Err(InterAppError::Native(error.message().to_string()))
                }
            }
        })
    }

    fn share(&self, _content: ShareContent) -> Task<ShareOutcome> {
        Box::pin(async { Err(InterAppError::Unsupported) })
    }
}
