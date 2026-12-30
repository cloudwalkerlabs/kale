use kale::prelude::*;

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
mod appkit;

fn archive_button(count: StoredSignal<u32>, shortcut: StoredSignal<bool>) -> Button {
    let title = count.clone().map_value(|n| format!("Archive ({n})"));
    let button = Button::new(title, move || count.update(count.read() + 1))
        .role(ButtonRole::Primary)
        .modifier(Modifier::new().height(32usize));
    customize(button, shortcut)
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
use appkit::customize;

#[cfg(not(all(target_os = "macos", not(feature = "gtk"))))]
fn customize(button: Button, _: StoredSignal<bool>) -> Button {
    button
}

kale::app!(screen);

fn main() {
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    if std::env::args().any(|arg| arg == "--check") {
        appkit::check();
        return;
    }

    run();
}

fn screen(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0);
    let shortcut = ctx.create_signal(false);
    let archive = archive_button(count, shortcut.clone());
    let content = Flex::new(
        FlexProps {
            align_items: AlignItems::Center,
            gap: FlexUnit::Absolute(12),
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(|_| archive);
    #[cfg(all(target_os = "macos", not(feature = "gtk")))]
    let content = content.with_child(move |_| {
        let label = shortcut.clone().map_value(|enabled| {
            if enabled {
                "Disable ⌘A shortcut"
            } else {
                "Enable ⌘A shortcut"
            }
            .to_owned()
        });
        Button::new(label, move || shortcut.update(!shortcut.read()))
    });
    let content = content.modifier(Modifier::new().paddings(EdgeInsets::all(16)));
    ctx.child(Window::new("Archive", content, 400.0, 100.0));
}
