/// 鼠标按钮
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other(u16),
}

/// 鼠标事件类型
#[derive(Debug, Clone)]
pub enum MouseEvent {
    Down {
        button: MouseButton,
    },
    Up {
        button: MouseButton,
    },
    Move,
    Wheel {
        delta_x: f32,
        delta_y: f32,
        modifiers: crate::input::ModifiersState,
    },
}
