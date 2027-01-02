mod accessibility;
mod button;
mod canvas;
mod divider;
mod drawer;
mod flex;
mod image;
mod inter_app;
mod label;
mod list;
mod menu_bar;
mod mount;
mod navigation_stack;
mod notifications;
mod notifications_bindings;
mod overlay;
mod panel;
mod picker;
pub mod platform;
mod pressable;
mod progress_indicator;
#[cfg(debug_assertions)]
mod screenshot;
mod scroll_view;
mod secure_input;
mod slider;
mod stack;
mod surface;
mod tab_view;
mod text_input;
mod toggle;
mod tray;
mod window;

pub use mount::{MountContainer, MountedView, mount_view};
pub use platform::WinUI;

use crate::widgets::{APP_LIFECYCLE, AppLifecycle, NativeView};
use kale_core::{ReactiveScope, SetupContext};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::Controls::XamlControlsResources;
use naui_winui3::Microsoft::UI::Xaml::Markup::{
    IXamlMetadataProvider, IXamlMetadataProvider_Impl, IXamlType, XmlnsDefinition,
};
use naui_winui3::Microsoft::UI::Xaml::XamlTypeInfo::XamlControlsXamlMetaDataProvider;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationInitializationCallback, IApplicationFactory, IApplicationFactory_Vtbl,
    IApplicationOverrides, IApplicationOverrides_Impl, LaunchActivatedEventArgs,
    ResourceDictionary, UIElement,
};
use naui_winui3::Windows::UI::Xaml::Interop::TypeName;
use naui_winui3::{ApartmentType, ChildClass, Compose, CreateInstanceFn, bootstrap};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Wake, Waker};
use windows_core::imp::WeakRefCount;
use windows_core::{IInspectable_Vtbl, IUnknown, Interface, Ref, Result, implement};

pub(crate) type NativeViewHandle = UIElement;

pub(crate) static VIEW_REGISTRY_KEY: kale_core::ContextKey<
    Rc<dyn crate::widgets::NativeViewRegistry<NativeViewHandle>>,
> = kale_core::ContextKey::new();

thread_local! {
    // Worker wakers only carry a scheduler. Resolve its UI-thread scope when
    // the dispatcher runs the callback, without retaining a disposed pane.
    static RUNTIMES: RefCell<HashMap<usize, Weak<Runtime>>> = RefCell::new(HashMap::new());
    static APP_SETUP: RefCell<Option<Box<dyn FnOnce(&mut SetupContext)>>> = const { RefCell::new(None) };
    static APP_INSTANCE: RefCell<Option<Application>> = const { RefCell::new(None) };
}

/// Thread-safe, `Arc`-owned tick scheduler shared by all `Waker`s.
///
/// Keeping the scheduler behind `Arc` guarantees that worker threads waking a
/// future while the app is shutting down never dereference freed memory; once
/// `shutdown` is set, wakes become no-ops and any already-queued UI callback
/// exits without touching the reactive scope.
struct Scheduler {
    dispatcher: DispatcherQueue,
    tick_scheduled: AtomicBool,
    shutdown: AtomicBool,
}

impl Scheduler {
    fn key(&self) -> usize {
        self as *const Self as usize
    }

    fn schedule(self: &Arc<Self>) {
        if self.shutdown.load(Ordering::Acquire) {
            return;
        }
        if self.tick_scheduled.swap(true, Ordering::SeqCst) {
            return;
        }
        let scheduler = Arc::clone(self);
        let handler = DispatcherQueueHandler::new(move || {
            scheduler.tick_scheduled.store(false, Ordering::SeqCst);
            if scheduler.shutdown.load(Ordering::Acquire) {
                return Ok(());
            }
            let runtime = RUNTIMES.with(|entries| {
                entries
                    .borrow()
                    .get(&scheduler.key())
                    .and_then(Weak::upgrade)
            });
            if let Some(runtime) = runtime {
                runtime.tick_now();
            }
            Ok(())
        });
        if !self.dispatcher.TryEnqueue(&handler).unwrap_or(false) {
            self.tick_scheduled.store(false, Ordering::SeqCst);
        }
    }
}

impl Wake for Scheduler {
    fn wake(self: Arc<Self>) {
        self.schedule();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.schedule();
    }
}

#[implement(IApplicationOverrides, IXamlMetadataProvider)]
struct KaleApp {
    setup: RefCell<Option<Box<dyn FnOnce(&mut SetupContext)>>>,
    metadata: XamlControlsXamlMetaDataProvider,
    runtime: RefCell<Option<Rc<Runtime>>>,
}

impl ChildClass for KaleApp {
    type BaseType = Application;
    type FactoryInterface = IApplicationFactory;

    fn create_interface_fn(vtable: &IApplicationFactory_Vtbl) -> CreateInstanceFn {
        vtable.CreateInstance
    }

    fn identity_vtable(outer: &mut Self::Outer) -> &mut &'static IInspectable_Vtbl {
        &mut outer.identity
    }

    fn ref_count(outer: &Self::Outer) -> &WeakRefCount {
        &outer.count
    }

    fn into_outer(self) -> Self::Outer {
        Self::into_outer(self)
    }
}

impl IXamlMetadataProvider_Impl for KaleApp_Impl {
    fn GetXamlType(&self, r#type: &TypeName) -> Result<IXamlType> {
        self.metadata.GetXamlType(r#type)
    }

    fn GetXamlTypeByFullName(&self, full_name: &windows_core::HSTRING) -> Result<IXamlType> {
        self.metadata.GetXamlTypeByFullName(full_name)
    }

    fn GetXmlnsDefinitions(&self) -> Result<windows_core::Array<XmlnsDefinition>> {
        self.metadata.GetXmlnsDefinitions()
    }
}

impl IApplicationOverrides_Impl for KaleApp_Impl {
    fn OnLaunched(&self, _args: Ref<'_, LaunchActivatedEventArgs>) -> Result<()> {
        // Load Fluent 2 WinUI control resources so controls (Button, Slider,
        // ProgressRing, TextBox, etc.) have their native styles.
        if let Ok(app) = Application::Current() {
            if let Ok(resources) = app.Resources() {
                if let Ok(merged) = resources.MergedDictionaries() {
                    if let Ok(controls_res) = XamlControlsResources::new() {
                        if let Ok(dict) = controls_res.cast::<ResourceDictionary>() {
                            let _ = merged.Append(&dict);
                        }
                    }
                }
            }
        }

        if let Some(setup) = self.setup.borrow_mut().take() {
            let (runtime, mut ctx) = Runtime::new()?;
            *self.runtime.borrow_mut() = Some(runtime.clone());
            notifications::install(&ctx);
            inter_app::install(&ctx);
            let lifecycle = ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive);
            ctx.set_static_context(&window::LIFECYCLE, window::Lifecycle::new(lifecycle));
            let app_menu_rev = ctx.create_signal(0u64);
            ctx.set_static_context(&menu_bar::APP_MENU_REVISION, app_menu_rev);
            setup(&mut ctx);
            runtime.scheduler.schedule();
        }

        Ok(())
    }
}

fn initialize_windows_app_sdk() -> Option<bootstrap::PackageDependency> {
    // Prefer stable Windows App SDK 1.x releases first (1.8, 1.7, 1.6, ...),
    // falling back to any other installed runtime version.
    const PREFERRED: &[bootstrap::Version] = &[
        bootstrap::Version::V1_8,
        bootstrap::Version::Cbs1_8,
        bootstrap::Version::V1_7,
        bootstrap::Version::V1_6,
        bootstrap::Version::Cbs1_6,
        bootstrap::Version::V1_5,
        bootstrap::Version::V2,
        bootstrap::Version::Cbs2,
    ];
    for &version in PREFERRED.iter().chain(bootstrap::Version::ALL.iter()) {
        if let Ok(dep) = bootstrap::PackageDependency::initialize(version) {
            tracing::debug!(?dep, "initialized Windows App SDK package dependency");
            return Some(dep);
        }
    }
    None
}

pub fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
    let _package_dependency = initialize_windows_app_sdk()
        .expect("failed to initialize Windows App SDK runtime; install Windows App Runtime 1.6+");
    naui_winui3::init_apartment(ApartmentType::SingleThreaded)
        .expect("failed to initialize WinRT STA apartment");

    APP_SETUP.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(setup) as Box<dyn FnOnce(&mut SetupContext)>);
    });

    let callback = ApplicationInitializationCallback::new(|_| {
        let setup = APP_SETUP.with(|slot| slot.borrow_mut().take());
        let metadata = XamlControlsXamlMetaDataProvider::new()?;
        let app = Compose::compose(KaleApp {
            setup: RefCell::new(setup),
            metadata,
            runtime: RefCell::new(None),
        })?;
        APP_INSTANCE.with(|slot| {
            *slot.borrow_mut() = Some(app);
        });
        Ok(())
    });

    Application::Start(&callback).expect("failed to start WinUI application");

    notifications::shutdown();
    tray::cleanup_all();

    APP_INSTANCE.with(|slot| {
        slot.borrow_mut().take();
    });
}

static RUNTIME: kale_core::ContextKey<Weak<Runtime>> = kale_core::ContextKey::new();

struct Runtime {
    scope: ReactiveScope,
    scheduler: Arc<Scheduler>,
    in_tick: Cell<bool>,
}

impl Runtime {
    fn new() -> Result<(Rc<Self>, SetupContext)> {
        let runtime = Rc::new(Self {
            scope: ReactiveScope::default(),
            scheduler: Arc::new(Scheduler {
                dispatcher: DispatcherQueue::GetForCurrentThread()?,
                tick_scheduled: AtomicBool::new(false),
                shutdown: AtomicBool::new(false),
            }),
            in_tick: Cell::new(false),
        });
        let weak = Rc::downgrade(&runtime);
        RUNTIMES.with(|entries| {
            entries
                .borrow_mut()
                .insert(runtime.scheduler.key(), weak.clone());
        });
        let ctx = SetupContext::new_root(&runtime.scope);
        ctx.set_static_context(&RUNTIME, weak);
        Ok((runtime, ctx))
    }

    fn tick_now(&self) {
        if self.scheduler.shutdown.load(Ordering::Acquire) || self.in_tick.replace(true) {
            return;
        }
        let waker = Waker::from(self.scheduler.clone());
        self.scope.tick(&mut Context::from_waker(&waker));
        self.in_tick.set(false);
    }

    fn shutdown(&self) {
        if self.scheduler.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        RUNTIMES.with(|entries| {
            entries.borrow_mut().remove(&self.scheduler.key());
        });
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) fn hstring(value: impl AsRef<str>) -> windows_core::HSTRING {
    windows_core::HSTRING::from(value.as_ref())
}

pub(crate) fn ignore_error<T>(result: windows_core::Result<T>) {
    if let Err(error) = result {
        tracing::warn!(?error, "WinUI call failed");
    }
}

pub(crate) fn to_element<T: Interface>(value: &T) -> NativeViewHandle {
    value
        .cast()
        .expect("WinUI control should cast to UIElement")
}

/// Returns the COM object identity pointer (`IUnknown*`), which is stable and
/// unique for the lifetime of a WinRT object regardless of which interface
/// wrapper is held.
pub(crate) fn com_identity<T: Interface>(value: &T) -> usize {
    value
        .cast::<IUnknown>()
        .map(|u| u.as_raw() as usize)
        .unwrap_or_else(|_| value.as_raw() as usize)
}

/// Creates a WinUI element once per mount on the UI thread. The factory can
/// install listeners and register their removal with [`SetupContext::on_cleanup`].
/// The resulting component keeps the concrete handle for `.bind(...)` and
/// registers the base view with the nearest Kale container.
pub fn native_view<T>(
    create: impl FnOnce(&mut SetupContext) -> T + 'static,
) -> NativeView<UIElement, T>
where
    T: Interface + Clone + 'static,
    for<'a> &'a T: windows_core::Param<UIElement>,
{
    NativeView::from_factory(create, |view| to_element(&view), &VIEW_REGISTRY_KEY)
}
