use super::{Runtime, VIEW_REGISTRY_KEY, window};
use crate::widgets::{
    APP_LIFECYCLE, AppLifecycle, COLOR_SCHEME, CONTENT_INSETS, ContentBounds, LAYOUT_DIRECTION,
    LOCALE, LayoutDirection, NativeViewRegistry, WINDOW_INSETS,
};
use kale_core::{ComponentId, SetupContext, StoredSignal};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, ContentControl, Grid, Panel, StackPanel};
use naui_winui3::Microsoft::UI::Xaml::{FlowDirection, FrameworkElement, UIElement};
use std::rc::Rc;
use windows_core::{IInspectable, Interface};

/// A native WinUI host for a single Kale pane.
pub trait MountContainer {
    /// Attach the pane and return a callback that removes it only if it is
    /// still in this container. Leave any replacement content intact.
    fn attach_kale_child(&self, child: &UIElement) -> Box<dyn FnOnce()>;
}

impl MountContainer for Panel {
    fn attach_kale_child(&self, child: &UIElement) -> Box<dyn FnOnce()> {
        let children = self.Children().expect("WinUI panel children");
        children.Append(child).expect("attach Kale pane");
        let child = child.clone();
        Box::new(move || {
            let mut index = 0;
            if children.IndexOf(&child, &mut index).unwrap_or(false) {
                super::ignore_error(children.RemoveAt(index));
            }
        })
    }
}

impl MountContainer for Grid {
    fn attach_kale_child(&self, child: &UIElement) -> Box<dyn FnOnce()> {
        self.cast::<Panel>()
            .expect("Grid is a Panel")
            .attach_kale_child(child)
    }
}

impl MountContainer for StackPanel {
    fn attach_kale_child(&self, child: &UIElement) -> Box<dyn FnOnce()> {
        self.cast::<Panel>()
            .expect("StackPanel is a Panel")
            .attach_kale_child(child)
    }
}

impl MountContainer for Border {
    fn attach_kale_child(&self, child: &UIElement) -> Box<dyn FnOnce()> {
        assert!(self.Child().is_err(), "mount_view requires an empty Border");
        self.SetChild(child).expect("attach Kale pane");
        let parent = self.clone();
        let child = child.clone();
        Box::new(move || {
            if parent.Child().as_ref() == Ok(&child) {
                super::ignore_error(parent.SetChild(None));
            }
        })
    }
}

impl MountContainer for ContentControl {
    fn attach_kale_child(&self, child: &UIElement) -> Box<dyn FnOnce()> {
        assert!(
            self.Content().is_err(),
            "mount_view requires an empty ContentControl"
        );
        let child = child.cast::<IInspectable>().expect("inspectable pane");
        self.SetContent(&child).expect("attach Kale pane");
        let parent = self.clone();
        Box::new(move || {
            if parent.Content().as_ref() == Ok(&child) {
                super::ignore_error(parent.SetContent(None));
            }
        })
    }
}

/// UI-thread owner of a mounted pane. Keep it alive across navigation and
/// temporary XAML unloads. Dropping it disposes the scope and detaches the pane.
pub struct MountedView {
    element: UIElement,
    runtime: Rc<Runtime>,
    root: ComponentId,
    lifecycle: StoredSignal<AppLifecycle>,
    detach: Option<Box<dyn FnOnce()>>,
}

impl MountedView {
    /// The pane's outer element, for native layout and focus operations.
    pub fn element(&self) -> &UIElement {
        &self.element
    }

    /// Whether the reactive scope is still live, independent of XAML loading.
    pub fn is_mounted(&self) -> bool {
        self.detach.is_some()
    }

    /// Forward host lifecycle changes. Background updates flush synchronously
    /// unless the pane is already ticking.
    pub fn set_lifecycle(&self, value: AppLifecycle) {
        if self.is_mounted() {
            self.lifecycle.update_if_changes(value);
            if value == AppLifecycle::Background {
                self.runtime.tick_now();
            }
        }
    }

    /// Dispose and detach once. Subsequent calls have no effect.
    pub fn unmount(&mut self) {
        if let Some(detach) = self.detach.take() {
            self.runtime.shutdown();
            self.runtime.scope.dispose_component(self.root);
            detach();
        }
    }
}

impl Drop for MountedView {
    fn drop(&mut self) {
        self.unmount();
    }
}

/// Mount one Kale subtree in an existing WinUI 3 application on its UI thread.
///
/// The host owns the STA, Windows App SDK, XAML resources and dispatcher.
/// Each pane has its own scope, lifecycle, shortcuts and content bounds.
/// Panics if the thread lacks a dispatcher, attachment fails, or a single-child
/// container is occupied. Keep the returned handle until permanent removal.
pub fn mount_view<C: MountContainer>(
    parent: &C,
    setup: impl FnOnce(&mut SetupContext),
) -> MountedView {
    let (runtime, mut ctx) = Runtime::new().expect("mount_view requires a WinUI UI thread");
    let host = Border::new().expect("create Kale host");
    let element = super::to_element(&host);
    let detach = parent.attach_kale_child(&element);
    let mounted = MountedView {
        element,
        runtime,
        root: ctx.component_id(),
        lifecycle: ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive),
        detach: Some(detach),
    };

    ctx.provide_context(&WINDOW_INSETS, Default::default());
    ctx.set_static_context(&CONTENT_INSETS, Default::default());
    ctx.provide_context(&LOCALE, window::user_locale());
    let root = host
        .cast::<FrameworkElement>()
        .expect("Border is a FrameworkElement");
    ctx.set_static_context(&window::ROOT_ELEMENT, root.clone());
    let initial = ContentBounds::sanitized(
        root.ActualWidth().unwrap_or_default() as f32,
        root.ActualHeight().unwrap_or_default() as f32,
    );
    window::watch_content_bounds(&ctx, &host, initial);
    let scheme = ctx.provide_context(&COLOR_SCHEME, window::color_scheme(&root));
    let direction = ctx.provide_context(&LAYOUT_DIRECTION, layout_direction(&root));
    window::watch_appearance(&ctx, root, true, move |element| {
        direction.update_if_changes(layout_direction(element));
        scheme.update_if_changes(window::color_scheme(element));
    });
    window::provide_shortcuts(&ctx, &host);
    ctx.set_static_context(
        &VIEW_REGISTRY_KEY,
        Rc::new(window::WindowViewRegistry(host)) as Rc<dyn NativeViewRegistry<_>>,
    );
    setup(&mut ctx);
    mounted.runtime.tick_now();
    mounted
}

fn layout_direction(element: &FrameworkElement) -> LayoutDirection {
    if element
        .FlowDirection()
        .is_ok_and(|dir| dir == FlowDirection::RightToLeft)
    {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    }
}
