//! App-scoped inter-app interaction: opening external URLs, presenting the
//! native share sheet, and receiving inbound external launches (deep links,
//! Universal/App Links, custom URI schemes).
//!
//! Install once at the app state root via the native app runner (or
//! `TestHarness` in unit tests). Requests and inbound queues are process-local.

use futures::StreamExt;
use futures::channel::mpsc;
use futures::future::LocalBoxFuture;
use kale_core::{ContextKey, SetupContext, Signal};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

static EXTERNAL_APPS: ContextKey<ExternalApps> = ContextKey::new();

/// Returns the inter-app service installed by the native app runner (or
/// `TestHarness`). Embedded views without an app runner return `None`.
pub fn use_external_apps(ctx: &SetupContext) -> Option<ExternalApps> {
    let service = ctx.use_context(&EXTERNAL_APPS)?.read();
    service.0.backend.start();
    Some(service)
}

/// An external trigger that launched or re-activated this application.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ActivationEvent {
    /// Another app or the OS launched or re-activated this app with a URL
    /// (deep link, Universal Link, App Link, or custom URI scheme).
    OpenUrl(String),
}

/// Payload passed to [`ExternalApps::share`]. At least `text` or `url` must
/// be non-empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ShareContent {
    pub text: Option<String>,
    pub url: Option<String>,
    pub title: Option<String>,
}

impl ShareContent {
    /// Creates a text-only share payload.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            url: None,
            title: None,
        }
    }

    /// Creates a URL-only share payload.
    pub fn url(url: impl Into<String>) -> Self {
        Self {
            text: None,
            url: Some(url.into()),
            title: None,
        }
    }

    /// Sets the body text to share.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Sets a URL to include in the share payload.
    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }

    /// Sets an optional Android chooser title and subject, or a WinUI share title.
    ///
    /// AppKit and UIKit ignore this field on [`ExternalApps::share`]. When a
    /// mail draft requires a subject on Apple platforms, use the native
    /// `share_with_subject` path on `kale::platform::appkit` or
    /// `kale::platform::uikit`.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Returns `true` when neither `text` nor `url` contains non-whitespace characters.
    pub fn is_empty(&self) -> bool {
        let has_text = self.text.as_deref().is_some_and(|s| !s.trim().is_empty());
        let has_url = self.url.as_deref().is_some_and(|s| !s.trim().is_empty());
        !has_text && !has_url
    }

    /// Formats a combined plain-text representation for platforms whose share
    /// sheet takes a single text payload (such as Android `ACTION_SEND`).
    pub fn combined_text(&self) -> String {
        match (
            self.text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            self.url.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        ) {
            (Some(text), Some(url)) => format!("{text}\n{url}"),
            (Some(text), None) => text.to_string(),
            (None, Some(url)) => url.to_string(),
            (None, None) => String::new(),
        }
    }
}

/// Result of presenting a native share sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShareOutcome {
    /// The user completed sharing with a target app or service.
    Completed,
    /// The user dismissed the share sheet without sharing.
    Cancelled,
    /// The platform presented the share sheet, but does not report whether
    /// the target app finished sending the content.
    Dispatched,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InterAppError {
    InvalidUrl(String),
    EmptyShareContent,
    Unsupported,
    Unavailable,
    HandlerAlreadyRegistered,
    Native(String),
}

impl std::fmt::Display for InterAppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(url) => write!(f, "Invalid URL: {url}"),
            Self::EmptyShareContent => f.write_str("Share content must include text or a URL"),
            Self::Unsupported => {
                f.write_str("This inter-app capability is not supported on this platform")
            }
            Self::Unavailable => f.write_str("The host window or inter-app service is unavailable"),
            Self::HandlerAlreadyRegistered => {
                f.write_str("An activation handler is already registered")
            }
            Self::Native(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for InterAppError {}

pub(crate) type Task<T> = LocalBoxFuture<'static, Result<T, InterAppError>>;

pub(crate) trait Backend {
    fn start(&self) {}
    fn open_url(&self, url: String) -> Task<bool>;
    fn share(&self, content: ShareContent) -> Task<ShareOutcome>;
}

type Handler = Rc<RefCell<dyn FnMut(ActivationEvent)>>;

/// Thread-safe handle used by native platform hooks to enqueue inbound
/// activation events before or after the reactive root is constructed.
#[derive(Clone)]
pub(crate) struct ActivationSender(mpsc::UnboundedSender<Option<ActivationEvent>>);

impl ActivationSender {
    pub fn open_url(&self, url: impl Into<String>) -> bool {
        let Ok(url) = validate_url(&url.into()) else {
            return false;
        };
        self.0
            .unbounded_send(Some(ActivationEvent::OpenUrl(url)))
            .is_ok()
    }

    #[cfg(any(test, feature = "test-utils"))]
    pub fn send(&self, event: ActivationEvent) -> bool {
        self.0.unbounded_send(Some(event)).is_ok()
    }
}

/// Queue bridging native launch/activation callbacks to the UI-thread tick loop.
pub(crate) struct ActivationEvents {
    pub sender: ActivationSender,
    receiver: mpsc::UnboundedReceiver<Option<ActivationEvent>>,
}

impl ActivationEvents {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded();
        Self {
            sender: ActivationSender(sender),
            receiver,
        }
    }
}

struct State {
    backend: Box<dyn Backend>,
    sender: ActivationSender,
    handler: RefCell<Option<Handler>>,
}

/// Handle for opening external URLs, presenting the OS share sheet, and
/// handling inbound app activations.
#[derive(Clone)]
pub struct ExternalApps(Rc<State>);

impl ExternalApps {
    pub(crate) fn install(
        ctx: &SetupContext,
        backend: impl Backend + 'static,
        events: ActivationEvents,
    ) {
        let state = Rc::new(State {
            backend: Box::new(backend),
            sender: events.sender,
            handler: RefCell::new(None),
        });
        ctx.set_static_context(&EXTERNAL_APPS, Self(state.clone()));
        let mut receiver = Some(events.receiver);
        ctx.create_resource((), move |()| {
            let mut receiver = receiver.take().unwrap();
            let state = state.clone();
            async move {
                let mut pending = VecDeque::new();
                while let Some(event) = receiver.next().await {
                    pending.extend(event);
                    loop {
                        let Some(handler) = state.handler.borrow().clone() else {
                            break;
                        };
                        let Some(next) = pending.pop_front() else {
                            break;
                        };
                        handler.borrow_mut()(next);
                    }
                }
            }
        });
    }

    /// Registers the app-level inbound activation handler. Any events queued
    /// during cold start before registration are delivered in FIFO order on the
    /// UI thread. Disposing `ctx` unregisters the handler without dropping
    /// undelivered events.
    pub fn on_activation(
        &self,
        ctx: &SetupContext,
        handler: impl FnMut(ActivationEvent) + 'static,
    ) -> Result<(), InterAppError> {
        if self.0.handler.borrow().is_some() {
            return Err(InterAppError::HandlerAlreadyRegistered);
        }
        self.0.handler.replace(Some(Rc::new(RefCell::new(handler))));
        ctx.on_cleanup({
            let state = self.0.clone();
            move || {
                state.handler.take();
            }
        });
        let _ = self.0.sender.0.unbounded_send(None);
        Ok(())
    }

    /// Opens `url` in the platform's default external handler (`https:`,
    /// `mailto:`, `tel:`, custom URI schemes, etc.). Returns `Ok(true)` when
    /// handed off to a handler and `Ok(false)` if no handler accepted it.
    pub async fn open_url(&self, url: &str) -> Result<bool, InterAppError> {
        let url = validate_url(url)?;
        self.0.backend.open_url(url).await
    }

    /// Presents the platform's native share sheet for `content`.
    ///
    /// GTK returns [`InterAppError::Unsupported`] for valid content.
    /// Android, AppKit and WinUI report [`ShareOutcome::Dispatched`]
    /// after handing off the request. UIKit reports completion or cancellation.
    ///
    /// `ShareContent::title` is an optional platform hint (ignored by AppKit
    /// and UIKit). For Apple mail drafts that require a subject, use
    /// `share_with_subject` from `kale::platform::appkit` or
    /// `kale::platform::uikit`.
    pub async fn share(&self, content: ShareContent) -> Result<ShareOutcome, InterAppError> {
        let content = normalize_share_content(content)?;
        self.0.backend.share(content).await
    }
}

/// Validates and normalizes a [`ShareContent`] payload before dispatch.
pub(crate) fn normalize_share_content(
    mut content: ShareContent,
) -> Result<ShareContent, InterAppError> {
    if content.is_empty() {
        return Err(InterAppError::EmptyShareContent);
    }
    if let Some(url) = content.url.as_deref() {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            content.url = None;
        } else {
            content.url = Some(validate_url(trimmed)?);
        }
    }
    if let Some(text) = content.text.as_deref()
        && text.trim().is_empty()
    {
        content.text = None;
    }
    if let Some(title) = content.title.as_deref()
        && title.trim().is_empty()
    {
        content.title = None;
    }
    Ok(content)
}

/// Validates and trims a required share subject for native Apple mail paths.
#[cfg(any(
    test,
    all(target_os = "macos", feature = "appkit"),
    all(target_os = "ios", feature = "uikit")
))]
pub(crate) fn normalize_share_subject(subject: String) -> Result<String, InterAppError> {
    let trimmed = subject.trim();
    if trimmed.is_empty() {
        return Err(InterAppError::Native(
            "Share subject must not be empty".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Returns `subject` only when `chosen_activity` matches `target_activity`.
#[cfg(any(test, all(target_os = "ios", feature = "uikit")))]
pub(crate) fn subject_for_activity<'a>(
    target_activity: &str,
    chosen_activity: Option<&str>,
    subject: &'a str,
) -> &'a str {
    if chosen_activity == Some(target_activity) {
        subject
    } else {
        ""
    }
}

/// Maps UIKit `UIActivityViewController` completion callback values for a
/// targeted subject-aware share.
#[cfg(any(test, all(target_os = "ios", feature = "uikit")))]
pub(crate) fn classify_targeted_activity_completion(
    target_activity: &str,
    chosen_activity: Option<&str>,
    completed: bool,
    error: Option<String>,
) -> Result<ShareOutcome, InterAppError> {
    if let Some(err) = error {
        return Err(InterAppError::Native(err));
    }
    if !completed {
        return Ok(ShareOutcome::Cancelled);
    }
    if chosen_activity == Some(target_activity) {
        Ok(ShareOutcome::Completed)
    } else {
        Err(InterAppError::Unsupported)
    }
}

/// Validates an RFC 3986 scheme prefix and forbids control characters or whitespace.
pub(crate) fn validate_url(raw: &str) -> Result<String, InterAppError> {
    let trimmed = raw.trim();
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(InterAppError::InvalidUrl(raw.to_string()));
    }
    let Some((scheme, rest)) = trimmed.split_once(':') else {
        return Err(InterAppError::InvalidUrl(raw.to_string()));
    };
    let mut scheme_bytes = scheme.bytes();
    let valid_scheme = scheme_bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && scheme_bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    if !valid_scheme || rest.is_empty() {
        return Err(InterAppError::InvalidUrl(raw.to_string()));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests;
