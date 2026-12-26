pub(crate) mod accessibility;
mod alert;
pub(crate) mod box_with_bounds;

mod button;
mod canvas;
mod color;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
pub(crate) use color::prefers_black_foreground;
mod common_modifiers;
mod context_menu;
mod divider;
mod drawer;
mod file_picker;
mod flex;
mod focus;
mod hosted_view;
mod image;
mod image_codec;
mod label;
mod lazy_list;
mod list;
mod list_diff;
#[cfg_attr(
    not(any(
        test,
        feature = "android",
        feature = "appkit",
        feature = "gtk",
        feature = "uikit",
        feature = "winui",
        feature = "test-utils"
    )),
    allow(dead_code)
)]
pub(crate) mod list_state;
mod locale;
mod menu_bar;
mod modifier;
mod native;
mod nav_stack;
mod navigation_stack;
pub(crate) mod permission;
mod picker;
mod platform;
pub(crate) mod pressable;
mod progress_indicator;
mod rich_text;
#[cfg(any(
    all(feature = "appkit", target_os = "macos"),
    all(feature = "uikit", target_os = "ios"),
    feature = "gtk"
))]
pub(crate) mod rich_text_options;
pub(crate) mod scroll_view;
pub(crate) mod secure_input;
mod sheet;
mod shortcut;
mod slider;
pub(crate) mod stack;
pub(crate) mod surface;
mod system_tray;
mod tab_view;
pub mod taffy;
mod taffy_modifier;
#[cfg(test)]
mod taffy_tests;
mod text_editor;
pub(crate) mod text_input;
mod theme;
mod toast;
mod toggle;
mod window;

pub use accessibility::{Accessibility, AccessibilityRole, NativeAccessibility};
pub use alert::{Alert, AlertAction, AlertActionRole, AlertPlatform};
pub use box_with_bounds::{BoxWithBounds, StackWithBounds};

#[cfg(any(
    feature = "appkit",
    feature = "uikit",
    feature = "android",
    feature = "gtk",
    feature = "winui",
))]
pub(crate) use button::button_icon_size;
pub use button::{Button, ButtonRole};
pub use canvas::{
    Canvas, CanvasSize, DrawCommand, DrawContext, LineCap, LineJoin, Path, PathSegment, Point,
    RecordingDrawContext, Rect, StrokeStyle,
};
pub use color::{COLOR_SCHEME, Color, ColorScheme};
pub use common_modifiers::*;
pub use context_menu::{ContextMenu, ContextMenuPlatform, MenuItem, MenuItemRole};
pub use divider::{Divider, DividerOrientation, NativeDivider};
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use drawer::mount_drawer_panes;
pub use drawer::{DEFAULT_DRAWER_WIDTH, DrawerPlatform, NavigationDrawer};
pub use file_picker::{FilePickResult, FilePicker, FilePickerPlatform, PickedFile};
pub use flex::*;
pub use focus::FocusHandle;
pub use hosted_view::HostedView;
#[cfg(any(feature = "winui", feature = "gtk"))]
pub(crate) use image::tint_svg_xml;
pub use image::{ContentFit, Image, VectorAsset};
pub use image_codec::ImageCodec;
pub use label::*;
pub use lazy_list::{LazyList, LazyListBuilder};
pub use list::{
    List, ListComparator, ListData, ListItems, ListOrientation, ListRow, RowFactory, SwipeAction,
    register_trailing_swipe_action, row_content, row_factory,
};
#[cfg(any(feature = "android", feature = "winui"))]
pub(crate) use list_diff::leading_item_changed;
pub use list_diff::{DiffOp, DiffResult, ListUpdate, diff, sequential_updates};
pub use list_state::{ListState, ScrollAlign};
#[allow(unused_imports)]
pub(crate) use locale::HorizontalAlignment;
pub use locale::{LAYOUT_DIRECTION, LOCALE, LayoutDirection};
#[cfg(feature = "winui")]
pub(crate) use menu_bar::MenuBarSpec;
#[cfg(any(
    test,
    feature = "appkit",
    feature = "gtk",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use menu_bar::MenuEntry;
#[cfg(any(feature = "appkit", feature = "gtk", feature = "winui"))]
pub(crate) use menu_bar::combined_enabled;
#[cfg(any(test, feature = "gtk", feature = "test-utils"))]
pub(crate) use menu_bar::normalize_entries;
#[cfg(feature = "appkit")]
pub(crate) use menu_bar::resolve_macos_menu_bar;
#[cfg(any(test, feature = "gtk", feature = "winui", feature = "test-utils"))]
pub(crate) use menu_bar::resolve_standard_menu_bar;
pub use menu_bar::{
    DesktopPlatform, Menu, MenuActionItem, MenuActionRole, MenuBar, MenuBarBuilder,
    MenuBarPlatform, MenuBuilder, MenuRadioGroup, MenuRole, MenuStandardEntry, MenuToggleItem,
    StandardMenuItem,
};
pub use modifier::*;
pub use native::*;
pub use nav_stack::NavStack;
#[cfg(any(feature = "android", feature = "winui"))]
pub(crate) use navigation_stack::NavBarLayoutResult;
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use navigation_stack::bind_routes;
pub use navigation_stack::{
    NavBarAction, NavRouteOptions, NavigationPlatform, NavigationStack, RouteContent,
};
#[cfg(any(feature = "appkit", feature = "android", feature = "winui"))]
pub(crate) use navigation_stack::{NavBarLayoutInput, layout_nav_bar};
pub use permission::{
    Permission, PermissionError, PermissionHandle, PermissionPlatform, PermissionResult,
    PermissionStatus,
};
pub use picker::Picker;
pub use platform::{APP_LIFECYCLE, AppLifecycle, Platform};
#[cfg(any(feature = "android", feature = "uikit"))]
pub(crate) use platform::{HostLifecycle, MobileLifecycle};
pub use pressable::{NativePressable, Pressable};
pub use progress_indicator::ProgressIndicator;
pub use rich_text::{RichLabel, RichText, RichTextBuilder, RichTextRun, RichTextStyle};
pub use scroll_view::{ScrollDirection, ScrollView};
pub use secure_input::SecureInput;
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use sheet::bind_sheet;
pub use sheet::{Sheet, SheetOptions, SheetPlatform};
pub use shortcut::{
    Key, KeyModifiers, KeyShortcut, SHORTCUT_REGISTRY, ShortcutRegistry, register_shortcut,
};
#[cfg(feature = "winui")]
pub(crate) use shortcut::{SHORTCUT_ACTIVE, scope_shortcuts_active};
pub use slider::Slider;
pub use stack::*;
pub use surface::SurfaceStyle;
pub use system_tray::{
    DockVisibility, SystemTray, SystemTrayPlatform, TrayEvent, TrayIcon, TrayScrollOrientation,
};
#[cfg(any(
    test,
    feature = "appkit",
    feature = "gtk",
    feature = "winui",
    feature = "test-utils"
))]
#[allow(unused_imports)]
pub(crate) use system_tray::{
    SystemTraySpec, TrayEventHandlers, is_supported_tray_standard_item, normalize_tray_entries,
};
pub use text_editor::*;
pub use text_input::*;
pub use theme::{
    THEME, TextStyle, Theme, ThemeColors, ThemeProvider, ThemeSpacing, ThemeTypography, use_theme,
};
#[allow(unused_imports)]
pub(crate) use theme::{contrasting_foreground, shade_color};
pub use toast::{
    ActiveToast, TOAST, Toast, ToastAction, ToastController, ToastDuration, ToastHost,
    ToastPlatform, provide_toast, use_toast,
};
pub use toggle::Toggle;
pub use window::*;

#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use tab_view::bind_tabs;
pub use tab_view::{TabPlatform, TabView};
