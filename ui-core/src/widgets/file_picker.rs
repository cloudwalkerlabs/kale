//! Single-file selection with the operating system's document picker.

use kale_core::SetupContext;
use std::cell::RefCell;
use std::io::{self, Read};
use std::rc::Rc;

/// A selected document. It may be backed by a provider rather than a local path.
pub struct PickedFile {
    name: String,
    open: Box<dyn FnOnce() -> io::Result<Box<dyn Read + Send>> + Send>,
}

impl PickedFile {
    /// Constructs a document from its display name and a deferred reader.
    pub fn new<R: Read + Send + 'static>(
        name: String,
        open: impl FnOnce() -> io::Result<R> + Send + 'static,
    ) -> Self {
        Self {
            name,
            open: Box::new(move || Ok(Box::new(open()?))),
        }
    }

    /// The document's display name. Treat it as user-provided text.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Opens the document for sequential reading. Opening and reading can
    /// block, so use a worker thread for large or provider-backed documents.
    pub fn open(self) -> io::Result<Box<dyn Read + Send>> {
        (self.open)()
    }
}

/// The result of a presented picker. `Ok(None)` means the user cancelled.
pub type FilePickResult = io::Result<Option<PickedFile>>;

/// Platform support for opening the host's native file picker.
pub trait FilePickerPlatform {
    fn file_picker(ctx: &SetupContext) -> FilePicker;
}

type Completion = Box<dyn FnOnce(FilePickResult)>;
type Dismiss = Box<dyn FnOnce()>;
type Present = dyn Fn(Completion) -> io::Result<Dismiss>;

struct PickerState {
    present: RefCell<Option<Rc<Present>>>,
    pending: RefCell<Option<Rc<Request>>>,
}

struct Request {
    complete: RefCell<Option<Completion>>,
    dismiss: RefCell<Option<Dismiss>>,
}

/// Opens a native file picker from a component's event handler.
#[derive(Clone)]
pub struct FilePicker {
    state: Rc<PickerState>,
}

impl FilePicker {
    /// Creates a picker tied to the component. The presenter returns a
    /// function that abandons the native request during component cleanup.
    pub fn new(
        ctx: &SetupContext,
        present: impl Fn(Completion) -> io::Result<Dismiss> + 'static,
    ) -> Self {
        let state = Rc::new(PickerState {
            present: RefCell::new(Some(Rc::new(present))),
            pending: RefCell::new(None),
        });
        ctx.on_cleanup({
            let state = state.clone();
            move || {
                state.present.take();
                let request = state.pending.take();
                if let Some(request) = request {
                    request.complete.take();
                    if let Some(dismiss) = request.dismiss.take() {
                        dismiss();
                    }
                }
            }
        });
        Self { state }
    }

    /// Presents the picker. A launch failure is returned directly. After a
    /// successful launch, the callback runs on the UI thread at most once.
    /// Each picker handle allows one outstanding request across its clones.
    pub fn pick(&self, complete: impl FnOnce(FilePickResult) + 'static) -> io::Result<()> {
        let present = self
            .state
            .present
            .borrow()
            .clone()
            .ok_or_else(|| io::Error::other("The file picker's component was disposed"))?;
        if self.state.pending.borrow().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "A file picker request is already pending",
            ));
        }

        let request = Rc::new(Request {
            complete: RefCell::new(Some(Box::new(complete))),
            dismiss: RefCell::new(None),
        });
        self.state.pending.replace(Some(request.clone()));

        let state = Rc::downgrade(&self.state);
        let pending = Rc::downgrade(&request);
        let launched = present(Box::new(move |result| {
            if let (Some(state), Some(request)) = (state.upgrade(), pending.upgrade())
                && let Some(complete) = request.complete.take()
            {
                state.pending.take();
                request.dismiss.take();
                complete(result);
            }
        }));

        match launched {
            Ok(dismiss) if self.state.present.borrow().is_none() => {
                dismiss();
                Ok(())
            }
            Ok(dismiss) => {
                request.dismiss.replace(Some(dismiss));
                Ok(())
            }
            Err(error) => {
                if request.complete.take().is_some() {
                    self.state.pending.take();
                }
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale_core::ReactiveScope;
    use std::cell::Cell;

    #[test]
    fn disposing_the_component_abandons_the_request_and_ignores_a_late_result() {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope).component_id();
        let native_completion = Rc::new(RefCell::new(None));
        let dismissed = Rc::new(Cell::new(false));
        let (component, picker) = scope.setup_child(root, |ctx| {
            let native_completion = native_completion.clone();
            let dismissed = dismissed.clone();
            FilePicker::new(ctx, move |complete| {
                native_completion.replace(Some(complete));
                let dismissed = dismissed.clone();
                Ok(Box::new(move || dismissed.set(true)))
            })
        });

        picker
            .pick(|_| panic!("disposed component received a result"))
            .unwrap();
        assert_eq!(
            picker.pick(|_| {}).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        scope.dispose_component(component);

        assert!(dismissed.get());
        native_completion.take().unwrap()(Ok(None));
        assert!(picker.pick(|_| {}).is_err());
    }

    #[test]
    fn launch_failure_clears_the_request_so_the_picker_can_be_reused() {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope).component_id();
        let (_, picker) = scope.setup_child(root, |ctx| {
            let fail_first = Cell::new(true);
            FilePicker::new(ctx, move |complete| {
                if fail_first.replace(false) {
                    return Err(io::Error::other("launch failed"));
                }
                complete(Ok(None));
                Ok(Box::new(|| panic!("completed request was dismissed")))
            })
        });

        assert!(picker.pick(|_| panic!("failed launch completed")).is_err());
        let called = Rc::new(Cell::new(false));
        picker
            .pick({
                let called = called.clone();
                move |result| {
                    assert!(result.unwrap().is_none());
                    called.set(true);
                }
            })
            .unwrap();
        assert!(called.get());
    }
}
