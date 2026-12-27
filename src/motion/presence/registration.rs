use crate::motion::membership::Member;
/// A weak view of one retained child, also usable by custom/manual exit work.
#[derive(Clone)]
pub struct PresenceHandle(
    std::rc::Weak<std::cell::RefCell<crate::motion::membership::MemberState>>,
);
pub struct PresenceRegistration {
    member: PresenceHandle,
    lease: gfx_motion::presence::ExitLease,
}
#[derive(Clone)]
pub struct ExitCompletion {
    token: gfx_motion::presence::ExitToken,
    member: PresenceHandle,
}
impl PresenceHandle {
    pub(in crate::motion) fn new(member: &Member) -> Self {
        Self(std::rc::Rc::downgrade(&member.0))
    }
    pub fn is_present(&self) -> bool {
        self.0.upgrade().is_some_and(|member| {
            let member = member.borrow();
            member.root.is_some() && member.group.is_present()
        })
    }
    pub fn register(&self) -> Option<PresenceRegistration> {
        let member = self.0.upgrade()?;
        let member = member.borrow();
        member.root?;
        Some(PresenceRegistration {
            member: self.clone(),
            lease: member.group.register(),
        })
    }
    fn wake(&self) {
        if let Some(member) = self.0.upgrade()
            && let Some(redraw) = member.borrow().redraw.upgrade()
        {
            redraw.set(true);
        }
    }
}
impl PresenceRegistration {
    pub fn is_present(&self) -> bool {
        self.member.is_present()
    }
    pub fn exit_token(&self) -> Option<ExitCompletion> {
        Some(ExitCompletion {
            token: self.lease.exit_token()?,
            member: self.member.clone(),
        })
    }
}
impl Drop for PresenceRegistration {
    fn drop(&mut self) {
        self.member.wake();
    }
}
impl ExitCompletion {
    pub fn complete(&self) -> bool {
        if !self
            .member
            .0
            .upgrade()
            .is_some_and(|member| member.borrow().root.is_some())
        {
            return false;
        }
        let completed = self.token.complete();
        if completed {
            self.member.wake();
        }
        completed
    }
}
