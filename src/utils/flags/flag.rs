use std::ops::{BitAndAssign, BitOr, BitOrAssign, Not};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Flag(u32);

impl Flag {
    pub const fn new(pos: u32) -> Self {
        Self(1 << pos)
    }
    pub const fn from(val: u32) -> Self {
        Self(val)
    }
}

impl Flag {
    pub const EMPTY: Self = Self(0);

    pub fn contains_all(&self, flag: Flag) -> bool {
        (self.0 & flag.0) == flag.0
    }
    pub fn contains(&self, flag: Flag) -> bool {
        self.0 & flag.0 != 0
    }
    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }
    pub fn remove(&mut self, flag: Flag) -> Self {
        self.0 &= !flag.0;
        Self(self.0)
    }
    pub fn add(&mut self, flag: Flag) -> Self {
        self.0 |= flag.0;
        Self(self.0)
    }
}

impl BitOr for Flag {
    type Output = Flag;
    fn bitor(self, rhs: Self) -> Self::Output {
        Flag(self.0 | rhs.0)
    }
}

impl BitOrAssign for Flag {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAndAssign for Flag {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for Flag {
    type Output = Flag;
    fn not(self) -> Self::Output {
        Flag(!self.0)
    }
}
