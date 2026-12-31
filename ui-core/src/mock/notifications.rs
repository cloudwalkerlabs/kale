use crate::notifications::{
    Backend, NotificationContent, NotificationError, NotificationId, NotificationPermission, Task,
};
use std::cell::RefCell;
use std::rc::Rc;

/// An attempted submission, including attempts that returned an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationOperation {
    Post(NotificationId, NotificationContent),
    Withdraw(NotificationId),
}

struct State {
    permission: Result<NotificationPermission, NotificationError>,
    post_result: Result<(), NotificationError>,
    withdraw_result: Result<(), NotificationError>,
    operations: Vec<NotificationOperation>,
}

/// Controls the backend for [`TestHarness::with_notifications`](super::TestHarness::with_notifications).
/// Clones share configuration and history. By default permission is granted
/// and submissions succeed. Each configured result applies until changed.
#[derive(Clone)]
pub struct MockNotifications(Rc<RefCell<State>>);

impl Default for MockNotifications {
    fn default() -> Self {
        Self(Rc::new(RefCell::new(State {
            permission: Ok(NotificationPermission::Granted),
            post_result: Ok(()),
            withdraw_result: Ok(()),
            operations: Vec::new(),
        })))
    }
}

impl MockNotifications {
    /// Return all posts and withdrawals in submission order.
    pub fn operations(&self) -> Vec<NotificationOperation> {
        self.0.borrow().operations.clone()
    }

    /// Set the result for both permission checks and requests.
    pub fn set_permission(&self, result: Result<NotificationPermission, NotificationError>) {
        self.0.borrow_mut().permission = result;
    }

    /// Set the result of future posts independently of permission.
    pub fn set_post_result(&self, result: Result<(), NotificationError>) {
        self.0.borrow_mut().post_result = result;
    }

    /// Set the result of future withdrawals.
    pub fn set_withdraw_result(&self, result: Result<(), NotificationError>) {
        self.0.borrow_mut().withdraw_result = result;
    }
}

impl Backend for MockNotifications {
    fn permission(&self, _: bool) -> Task<NotificationPermission> {
        let result = self.0.borrow().permission.clone();
        Box::pin(async move { result })
    }

    fn post(&self, id: NotificationId, content: NotificationContent) -> Task<()> {
        let mut state = self.0.borrow_mut();
        state
            .operations
            .push(NotificationOperation::Post(id, content));
        let result = state.post_result.clone();
        Box::pin(async move { result })
    }

    fn withdraw(&self, id: NotificationId) -> Task<()> {
        let mut state = self.0.borrow_mut();
        state.operations.push(NotificationOperation::Withdraw(id));
        let result = state.withdraw_result.clone();
        Box::pin(async move { result })
    }
}
