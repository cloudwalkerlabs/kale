use super::MockPlatform;
use crate::widgets::permission::*;
use kale_core::{ContextKey, SetupContext, Signal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

static PERMISSIONS: ContextKey<MockPermissions> = ContextKey::new();

#[derive(Default)]
struct State {
    slot: Slot,
    status: RefCell<HashMap<Permission, PermissionResult>>,
    prompt: RefCell<Option<(Permission, Completion)>>,
}

/// Script authorization in a test harness. A prompt remains open until
/// the test responds. Unconfigured permissions start as `NotGranted`.
#[derive(Clone, Default)]
pub struct MockPermissions(Rc<State>);

impl MockPermissions {
    pub(crate) fn install(ctx: &SetupContext) -> Self {
        let mock = Self::default();
        ctx.set_static_context(&PERMISSIONS, mock.clone());
        mock
    }

    pub fn from_context(ctx: &SetupContext) -> Self {
        ctx.use_context(&PERMISSIONS)
            .expect("MockPermissions needs a TestHarness")
            .read()
    }

    /// Change the result of a passive check, for example after a Settings visit.
    pub fn set(&self, permission: Permission, status: PermissionResult) {
        self.0.status.borrow_mut().insert(permission, status);
    }

    pub fn pending(&self) -> Option<Permission> {
        self.0
            .prompt
            .borrow()
            .as_ref()
            .map(|(permission, _)| *permission)
    }

    /// Resolve the current prompt. Call `TestHarness::tick` to deliver the result.
    pub fn respond(&self, result: PermissionResult) {
        let (permission, finish) = self.0.prompt.take().expect("no pending permission request");
        self.set(permission, result);
        finish();
    }
}

impl PermissionPlatform for MockPlatform {
    fn permission(ctx: &SetupContext, permission: Permission) -> PermissionHandle {
        let mock = MockPermissions::from_context(ctx);
        PermissionHandle::new(
            ctx,
            Backend {
                slot: mock.0.slot.clone(),
                check: Box::new({
                    let mock = mock.clone();
                    move || match mock.0.status.borrow().get(&permission).cloned() {
                        None | Some(Ok(PermissionStatus::NotGranted)) => Ok(Access::Promptable),
                        Some(result) => result.map(Access::Decided),
                    }
                }),
                launch: Box::new(move |finish| {
                    mock.0.prompt.replace(Some((permission, finish)));
                    Ok(())
                }),
                #[cfg(all(feature = "android", target_os = "android"))]
                rationale: Box::new(|| Err(PermissionError::Unsupported)),
            },
        )
    }
}
