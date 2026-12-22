use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("File Picker Demo", contents, 490.0, 240.0));
}

#[cfg(any(target_os = "android", all(target_os = "macos", not(feature = "gtk"))))]
fn contents(ctx: &mut SetupContext) {
    use kale::widgets::PickedFile;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Clone)]
    enum Selection {
        Status(String),
        Document(Rc<RefCell<Option<PickedFile>>>),
    }

    let picker = kale::use_file_picker(ctx);
    let selection = ctx.create_signal(Selection::Status("No document selected".into()));
    let status = ctx.create_resource(selection.clone(), |selection| async move {
        match selection {
            Selection::Status(text) => text,
            Selection::Document(document) => {
                let document = document.take().expect("one read per selection");
                let (send, receive) = futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let _ = send.send(read_preview(document));
                });
                match receive.await {
                    Ok(Ok(message)) => message,
                    Ok(Err(error)) => format!("Could not read the document: {error}"),
                    Err(error) => format!("The document reader stopped: {error}"),
                }
            }
        }
    });

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(12),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
        .with_child(|_| Label::new("Native file picker").font_size(25.0))
        .with_child(|_| Label::new("Choose a document to read its first 64 KiB."))
        .with_child(move |_| {
            Button::new("Choose file…", move || {
                selection.update(Selection::Status("Waiting for a selection…".into()));
                let result = picker.pick({
                    let selection = selection.clone();
                    move |result| {
                        selection.update(match result {
                            Ok(Some(file)) => {
                                Selection::Document(Rc::new(RefCell::new(Some(file))))
                            }
                            Ok(None) => Selection::Status("Selection cancelled".into()),
                            Err(error) => Selection::Status(format!("Picker failed: {error}")),
                        });
                    }
                });
                if let Err(error) = result {
                    selection.update(Selection::Status(format!("Picker failed: {error}")));
                }
            })
        })
        .with_child(move |_| {
            Label::new(move || match status.read() {
                ResourceState::Loading(_) => "Working…".into(),
                ResourceState::Ready(text) => text,
            })
        }),
    );
}

#[cfg(any(target_os = "android", all(target_os = "macos", not(feature = "gtk"))))]
fn read_preview(file: kale::widgets::PickedFile) -> std::io::Result<String> {
    use std::io::{Read, copy, sink};

    let name = file.name().to_owned();
    let bytes = copy(&mut file.open()?.take(64 * 1024), &mut sink())?;
    Ok(format!("Read {bytes} bytes from {name}"))
}

#[cfg(not(any(target_os = "android", all(target_os = "macos", not(feature = "gtk")))))]
fn contents(ctx: &mut SetupContext) {
    ctx.child(Label::new(
        "The file picker demo is available on macOS (AppKit) and Android.",
    ));
}
