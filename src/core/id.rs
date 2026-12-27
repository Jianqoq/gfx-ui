use taffy::NodeId;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ElementId(pub(crate) NodeId);

impl ElementId {
    pub fn new(value: u64) -> Self {
        Self(NodeId::new(value))
    }

    pub fn retained(self, slot: u32) -> tileink::RetainedNodeId {
        tileink::RetainedNodeId::new(self.0.into(), slot)
    }

    pub(crate) fn as_u64(self) -> u64 {
        self.0.into()
    }
}
