use crate::utils::flags::flag::Flag;

pub type CommonFlag = Flag;

impl CommonFlag {
    pub const UNINITIALIZED: CommonFlag = Flag::new(0);
    pub const LAYOUT_DIRTY: CommonFlag = Flag::new(1);
    pub const SIZE_DIRTY: CommonFlag = Flag::new(2);
    pub const POSITION_DIRTY: CommonFlag = Flag::new(3);
    pub const POINTER_DIRTY: CommonFlag = Flag::new(4);
    pub const POINTER_TRANSFORM_DIRTY: CommonFlag = Flag::new(5);
}
