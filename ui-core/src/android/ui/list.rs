//! `List` on Android: a `RecyclerView` with a linear layout, driven by
//! `io.cloudwalkerlabs.kale.KaleListAdapter`.
//!
//! Each view holder owns a [`ListRow`], kept here under a key the holder
//! stores. A holder's first bind sets the row up; a later bind (a recycle, or a
//! content change) hands the row its new item and ticks at once, so the row
//! is up to date before the RecyclerView measures it. The adapter reports the
//! holders the RecyclerView drops, and their rows are disposed.
//!
//! List changes reach the adapter as `notifyItem*` calls computed from the
//! shared diff, so the RecyclerView animates them and keeps the rows of items
//! that stay.

use super::flex::Flex;
use super::{RecyclerView, TICK_WAKER, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::android::app::tick_now;
use crate::android::bindings::{
    KaleListAdapter, RecyclerView as RecyclerViewBinding, RecyclerViewAdapter,
};
use crate::android::java::{self, check, checked, with_env, with_env_checked};
use crate::widgets::list_state::{ListScroll, ScrollRequest};
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, ListUpdate,
    Modifier, NativeView, RowFactory, WithModifier, diff, leading_item_changed, row_content,
    row_factory, sequential_updates,
};
use jni::objects::{JClass, JObject};
use jni::refs::IntoAuto;
use jni::sys::{jboolean, jfloat, jint, jlong, jstring};
use jni::{Env, EnvUnowned};
use kale_core::{
    Component, ComponentId, ReadStoredSignal, SetupContext, Signal, WeakReactiveScope,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;
use std::task::Waker;

const NATIVES: &[(&str, &str, *mut c_void)] = &[
    (
        "nativeBind",
        "(JJLandroid/view/View;I)J",
        native_bind as *mut c_void,
    ),
    ("nativeScroll", "(JIIIFZZZ)V", native_scroll as *mut c_void),
    ("nativeRelease", "(JJ)V", native_release as *mut c_void),
    (
        "nativeStartSwipe",
        "(JJ)Ljava/lang/String;",
        native_start_swipe as *mut c_void,
    ),
    (
        "nativeFinishSwipe",
        "(JJ)Z",
        native_finish_swipe as *mut c_void,
    ),
];

fn adapter_binding(env: &mut Env) -> jni::errors::Result<Arc<KaleListAdapter>> {
    java::app_binding_with_natives::<KaleListAdapter>(env, NATIVES)
}

fn recycler_adapter_binding(env: &mut Env) -> jni::errors::Result<Arc<RecyclerViewAdapter>> {
    java::app_binding::<RecyclerViewAdapter>(env)
}

fn recycler_view_binding(env: &mut Env) -> jni::errors::Result<Arc<RecyclerViewBinding>> {
    java::app_binding::<RecyclerViewBinding>(env)
}

type SetupFn =
    Box<dyn FnOnce(ListOrientation, Modifier, Option<ListState>, bool, &mut SetupContext)>;

pub struct ListView {
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    swipe: bool,
    setup_fn: SetupFn,
}

impl Component for ListView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (self.setup_fn)(self.orientation, self.modifier, self.state, self.swipe, ctx)
    }
}

impl WithModifier for ListView {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl widgets::List for ListView {
    fn new_with_comparator<L, I, C, Comp>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
    {
        let factory = row_factory(component_factory);
        Self {
            orientation: ListOrientation::Vertical,
            modifier: Modifier::default(),
            state: None,
            swipe: false,
            setup_fn: Box::new(move |orientation, modifier, state, swipe, ctx| {
                setup_list(
                    ctx,
                    orientation,
                    modifier,
                    state,
                    swipe,
                    list_data,
                    factory,
                    list_comparator,
                );
            }),
        }
    }

    fn state(mut self, state: ListState) -> Self {
        self.state = Some(state);
        self
    }

    fn trailing_swipe_actions(mut self) -> Self {
        self.swipe = true;
        self
    }

    fn orientation(mut self, orientation: ListOrientation) -> Self {
        self.orientation = orientation;
        self
    }
}

/// What the Java adapter calls into, with the item type erased.
trait AdapterHost {
    /// Binds the item at `position` to the holder showing `row` (zero for a new
    /// holder, whose `frame` is still empty); returns the row now shown.
    fn bind(&self, row: jlong, frame: &JObject, position: usize) -> jlong;

    /// The holder showing `row` was dropped.
    fn release(&self, row: jlong);

    fn scrolled(&self, count: usize, metrics: ScrollMetrics);
    fn start_swipe(&self, row: jlong) -> Option<String>;
    fn finish_swipe(&self, row: jlong) -> bool;
}

struct ScrollMetrics {
    first: jint,
    last: jint,
    offset: f32,
    scrolling: bool,
    back: bool,
    forward: bool,
}

struct Adapter<I: 'static, Comp> {
    scope: WeakReactiveScope,
    list_id: ComponentId,
    adapter: JavaObject,
    recycler: RecyclerView,
    waker: Waker,
    factory: RowFactory<I>,
    comparator: Comp,
    /// The items the adapter shows, written by the list's effect and read by
    /// binds, which the RecyclerView makes outside of any effect.
    items: RefCell<ListItems<I>>,
    rows: RefCell<HashMap<jlong, ListRow<JavaObject, I>>>,
    next_row: Cell<jlong>,
    pending_swipe: RefCell<Option<(jlong, widgets::SwipeAction)>>,
    scroll: Option<Rc<ListScroll>>,
}

impl<I: Clone + 'static, Comp: ListComparator<I>> AdapterHost for Adapter<I, Comp> {
    fn bind(&self, row: jlong, frame: &JObject, position: usize) -> jlong {
        let (Some(scope), Some(item)) = (
            self.scope.upgrade(),
            self.items.borrow().get(position).cloned(),
        ) else {
            return row;
        };

        let recycled = self
            .rows
            .borrow()
            .get(&row)
            .map(|existing| existing.set_item(&item, &self.comparator))
            .is_some();
        if recycled {
            tick_now(&scope, &self.waker);
            return row;
        }

        let new_row = ListRow::new(&scope, self.list_id, &VIEW_REGISTRY_KEY, item, |item| {
            row_content::<Flex>(self.factory.borrow_mut()(item))
        });
        if let Some(view) = new_row.view() {
            with_env_checked("KaleListAdapter.attachRow", |env| {
                let binding = adapter_binding(env)?;
                binding
                    .bind(env, self.adapter.as_obj())?
                    .attachRow(env, frame, view.as_obj())
            });
        }
        let key = self.next_row.get();
        self.next_row.set(key + 1);
        self.rows.borrow_mut().insert(key, new_row);
        key
    }

    fn release(&self, row: jlong) {
        // Dispose outside the borrow: cleanups may reach back into the list.
        let removed = self.rows.borrow_mut().remove(&row);
        drop(removed);
    }

    fn start_swipe(&self, row: jlong) -> Option<String> {
        let action = self.rows.borrow().get(&row).and_then(ListRow::swipe_action);
        let title = action.as_ref().map(|action| action.title.clone());
        self.pending_swipe
            .replace(action.map(|action| (row, action)));
        title
    }

    fn finish_swipe(&self, row: jlong) -> bool {
        self.pending_swipe
            .take()
            .is_some_and(|(started, action)| row == started && (action.run)())
    }

    fn scrolled(&self, count: usize, metrics: ScrollMetrics) {
        let Some(scroll) = &self.scroll else { return };
        if let Some(request) = scroll.take_request(count) {
            self.scroll_to(request);
            return;
        }
        let range = if metrics.first < 0 || metrics.last < metrics.first {
            0..0
        } else {
            metrics.first as usize..metrics.last as usize + 1
        };
        scroll.report(
            count,
            range,
            metrics.offset,
            metrics.scrolling,
            metrics.back,
            metrics.forward,
        );
    }
}

impl<I: 'static, Comp> Adapter<I, Comp> {
    fn scroll_to(&self, request: ScrollRequest) {
        let align = match request.align {
            widgets::ScrollAlign::Start => 0,
            widgets::ScrollAlign::Center => 1,
            widgets::ScrollAlign::End => 2,
        };
        with_env_checked("KaleListAdapter.scrollTo", |env| {
            let binding = adapter_binding(env)?;
            binding.bind(env, self.adapter.as_obj())?.scrollTo(
                env,
                request.index as i32,
                align,
                request.animated,
                request.offset,
            )
        });
    }
}

impl<I: Clone + 'static, Comp: ListComparator<I>> Adapter<I, Comp> {
    /// Moves the adapter to `next` and tells the RecyclerView what changed.
    /// Returns `false`, changing nothing, while the RecyclerView computes a
    /// layout: it rejects adapter changes then, and a bind ticks the scope
    /// in the middle of one.
    fn update(&self, next: ListItems<I>) -> bool {
        let (computing_layout, at_start) =
            with_env_checked("RecyclerView.isComputingLayout", |env| {
                let rv_binding = recycler_view_binding(env)?;
                if rv_binding
                    .bind(env, self.recycler.as_obj())?
                    .isComputingLayout(env)?
                {
                    return Ok((true, false));
                }
                let adapter_b = adapter_binding(env)?;
                let at_start = adapter_b.bind(env, self.adapter.as_obj())?.isAtStart(env)?;
                Ok((false, at_start))
            });
        if computing_layout {
            return false;
        }

        let (updates, leading_changed) = {
            let mut items = self.items.borrow_mut();
            let previous = std::mem::replace(&mut *items, next);
            let sources = diff(&previous, &*items, &self.comparator)
                .old_index_for_new(previous.len(), items.len());
            let leading_changed = leading_item_changed(&sources);
            let updates = sequential_updates(&sources, previous.len(), |old, new| {
                !self
                    .comparator
                    .are_content_the_same(&previous[old], &items[new])
            });
            (updates, leading_changed)
        };

        let count = self.items.borrow().len();
        with_env_checked("notify RecyclerView adapter", |env| {
            let adapter_b = adapter_binding(env)?;
            let recycler_b = recycler_adapter_binding(env)?;
            let adapter = adapter_b.bind(env, self.adapter.as_obj())?;
            let recycler_adapter = recycler_b.bind(env, self.adapter.as_obj())?;
            adapter.set_itemCount(env, count as jint)?;
            for update in updates {
                match update {
                    ListUpdate::Remove { index, count } => recycler_adapter
                        .notifyItemRangeRemoved(env, index as jint, count as jint)?,
                    ListUpdate::Insert { index, count } => recycler_adapter
                        .notifyItemRangeInserted(env, index as jint, count as jint)?,
                    ListUpdate::Move { from, to } => {
                        recycler_adapter.notifyItemMoved(env, from as jint, to as jint)?
                    }
                    ListUpdate::Change { index, count } => {
                        adapter.notifyContentChanged(env, index as jint, count as jint)?
                    }
                }
            }
            Ok(())
        });
        if let Some(request) = self
            .scroll
            .as_ref()
            .and_then(|scroll| scroll.take_initial_restore(count))
        {
            self.scroll_to(request);
        } else if should_pin_to_start(
            at_start,
            leading_changed,
            count,
            self.scroll
                .as_ref()
                .is_some_and(|scroll| scroll.has_pending_request()),
        ) {
            with_env_checked("KaleListAdapter.pinToStart", |env| {
                let adapter_b = adapter_binding(env)?;
                adapter_b.bind(env, self.adapter.as_obj())?.pinToStart(env)
            });
        }
        true
    }
}

fn should_pin_to_start(
    at_start: bool,
    leading_changed: bool,
    count: usize,
    has_pending_request: bool,
) -> bool {
    at_start && leading_changed && count > 0 && !has_pending_request
}

fn setup_list<I, L, Comp>(
    ctx: &mut SetupContext,
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    swipe: bool,
    list_data: impl Signal<Value = L> + 'static,
    factory: RowFactory<I>,
    comparator: Comp,
) where
    I: Clone + 'static,
    L: ListData<I> + 'static,
    Comp: ListComparator<I> + 'static,
{
    let horizontal = orientation == ListOrientation::Horizontal;
    let activity = super::activity(ctx);
    let (adapter, recycler) = with_env_checked("KaleListAdapter.createView", |env| {
        let binding = adapter_binding(env)?;
        let adapter_local = binding.new(env, horizontal)?.auto();
        let adapter = JavaObject::new(env, &adapter_local);
        let rv_local = binding
            .bind(env, adapter.as_obj())?
            .createView(env, activity.as_obj())?
            .expect("createView returns a RecyclerView")
            .auto();
        Ok((adapter, RecyclerView(JavaObject::new(env, &rv_local))))
    });
    let waker = ctx
        .use_context(&TICK_WAKER)
        .expect("component must be set up under a KaleActivity")
        .read();

    let scroll = state.and_then(|state| state.bind(ctx));
    let host = Rc::new(Adapter {
        scope: ctx.scope().downgrade(),
        list_id: ctx.component_id(),
        adapter: adapter.clone(),
        recycler: recycler.clone(),
        waker,
        factory,
        comparator,
        items: RefCell::default(),
        rows: RefCell::new(HashMap::new()),
        next_row: Cell::new(1),
        pending_swipe: RefCell::new(None),
        scroll: scroll.clone(),
    });

    // A thin pointer to the fat `Rc<dyn _>` fits the Java `long` field.
    let handle = Box::into_raw(Box::new(host.clone() as Rc<dyn AdapterHost>));
    with_env_checked("KaleListAdapter.setup", |env| {
        let binding = adapter_binding(env)?;
        let receiver = binding.bind(env, adapter.as_obj())?;
        receiver.set_nativeHandle(env, handle as jlong)?;
        if swipe && !horizontal {
            receiver.setSwipeEnabled(env, true)?;
        }
        Ok(())
    });
    ctx.on_cleanup({
        let adapter = adapter.clone();
        move || {
            with_env_checked("KaleListAdapter.cleanup", |env| {
                let binding = adapter_binding(env)?;
                let receiver = binding.bind(env, adapter.as_obj())?;
                receiver.set_nativeHandle(env, 0)?;
                if swipe && !horizontal {
                    receiver.setSwipeEnabled(env, false)?;
                }
                Ok(())
            });
            // Drops the rows, disposing their components.
            drop(unsafe { Box::from_raw(handle) });
        }
    });

    if let Some(scroll) = scroll {
        with_env_checked("KaleListAdapter.reportScroll", |env| {
            let binding = adapter_binding(env)?;
            binding
                .bind(env, adapter.as_obj())?
                .set_reportScroll(env, true)
        });
        let adapter = adapter.clone();
        ctx.create_effect(move |_, _: Option<()>| {
            scroll.watch();
            with_env_checked("KaleListAdapter.scheduleScrollReport", |env| {
                let binding = adapter_binding(env)?;
                binding
                    .bind(env, adapter.as_obj())?
                    .scheduleScrollReport(env)
            });
        });
    }

    // Bumped when an update has to wait for the RecyclerView's layout to end,
    // so the effect runs again on the next tick.
    let retry = ctx.create_signal(());
    ctx.create_effect(move |_, _: Option<()>| {
        retry.read();
        if !host.update(ListItems::new(list_data.read())) {
            retry.update(());
        }
    });

    NativeView::from_parts(
        move |_| recycler,
        Into::into,
        |_, _| {},
        modifier,
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

pub(crate) fn register_natives(env: &mut Env) {
    let _ = checked(env, "KaleListAdapter", adapter_binding);
    let _ = checked(env, "RecyclerView$Adapter", recycler_adapter_binding);
    let _ = checked(env, "RecyclerView", recycler_view_binding);
}

/// The `handle` must come from [`setup_list`] and not yet be cleaned up; the
/// Java side only calls with a non-zero handle.
unsafe fn host_from_handle<'a>(handle: jlong) -> &'a dyn AdapterHost {
    unsafe { &**(handle as *const Rc<dyn AdapterHost>) }
}

extern "system" fn native_bind(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    row: jlong,
    frame: JObject,
    position: jint,
) -> jlong {
    let _guard = java::callback_loader(&class);
    unsafe { host_from_handle(handle) }.bind(row, &frame, position as usize)
}

extern "system" fn native_release(_env: EnvUnowned, class: JClass, handle: jlong, row: jlong) {
    let _guard = java::callback_loader(&class);
    unsafe { host_from_handle(handle) }.release(row);
}

extern "system" fn native_scroll(
    _env: EnvUnowned,
    _class: JClass,
    handle: jlong,
    count: jint,
    first: jint,
    last: jint,
    offset: jfloat,
    scrolling: jboolean,
    back: jboolean,
    forward: jboolean,
) {
    unsafe { host_from_handle(handle) }.scrolled(
        count as usize,
        ScrollMetrics {
            first,
            last,
            offset,
            scrolling,
            back,
            forward,
        },
    );
}

extern "system" fn native_start_swipe(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    row: jlong,
) -> jstring {
    let _guard = java::callback_loader(&class);
    let Some(title) = unsafe { host_from_handle(handle) }.start_swipe(row) else {
        return std::ptr::null_mut();
    };
    with_env(|env| {
        let string = env.new_string(&title);
        check(env, string, "swipe action title").into_raw()
    })
}

extern "system" fn native_finish_swipe(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    row: jlong,
) -> jboolean {
    let _guard = java::callback_loader(&class);
    unsafe { host_from_handle(handle) }.finish_swipe(row)
}
