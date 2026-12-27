use gfx_ui::{
    input::{ElementState, Key, KeyInput, ModifiersState, NamedKey},
    interaction::component_event::ActivationSource,
    var::StateCell,
};

use crate::devtools::widgets::{
    scroll_area::ScrollAreaController,
    tree_view::flatten::{FlatRow, node_by_path},
};

use super::TreeNode;

pub(super) enum TreeKeyCommand {
    Move(usize),
    SetExpanded(StateCell<bool>, bool),
}

pub(super) fn tree_key_command<T>(
    key: &Key,
    current: Option<usize>,
    rows: &[FlatRow],
    nodes: &[TreeNode<T>],
) -> Option<TreeKeyCommand> {
    if rows.is_empty() {
        return None;
    }
    let current = current.unwrap_or(0).min(rows.len() - 1);
    match key {
        Key::Named(NamedKey::ArrowUp) => Some(TreeKeyCommand::Move(current.saturating_sub(1))),
        Key::Named(NamedKey::ArrowDown) => {
            Some(TreeKeyCommand::Move((current + 1).min(rows.len() - 1)))
        }
        Key::Named(NamedKey::Home) => Some(TreeKeyCommand::Move(0)),
        Key::Named(NamedKey::End) => Some(TreeKeyCommand::Move(rows.len() - 1)),
        Key::Named(NamedKey::ArrowRight) => {
            let row = &rows[current];
            let node = node_by_path(nodes, &row.path)?;
            if node.is_branch() && !node.is_expanded() {
                Some(TreeKeyCommand::SetExpanded(node.expanded.clone(), true))
            } else if rows
                .get(current + 1)
                .is_some_and(|next| next.meta.depth > row.meta.depth)
            {
                Some(TreeKeyCommand::Move(current + 1))
            } else {
                None
            }
        }
        Key::Named(NamedKey::ArrowLeft) => {
            let row = &rows[current];
            let node = node_by_path(nodes, &row.path)?;
            if node.is_branch() && node.is_expanded() {
                Some(TreeKeyCommand::SetExpanded(node.expanded.clone(), false))
            } else {
                rows[..current]
                    .iter()
                    .rposition(|candidate| candidate.meta.depth < row.meta.depth)
                    .map(TreeKeyCommand::Move)
            }
        }
        _ => None,
    }
}

pub(super) fn is_tree_activation_key(input: &KeyInput, modifiers: ModifiersState) -> bool {
    input.state == ElementState::Pressed
        && !input.repeat
        && modifiers.is_empty()
        && matches!(
            input.logical_key,
            Key::Named(NamedKey::Enter | NamedKey::Space)
        )
}

pub(super) fn ensure_index_visible(
    scroll: &ScrollAreaController,
    index: usize,
    row_height: f32,
) -> anyhow::Result<()> {
    let current = scroll.offset().1;
    let viewport = scroll
        .viewport()
        .ok_or_else(|| anyhow::anyhow!("virtual tree viewport has not completed layout"))?
        .height;
    if viewport <= 0.0 {
        return Ok(());
    }
    let top = index as f32 * row_height;
    let bottom = top + row_height;
    let next = if top < current {
        top
    } else if bottom > current + viewport {
        bottom - viewport
    } else {
        current
    };
    scroll.vertical_controller().set_offset(next)?;
    Ok(())
}

pub(super) fn activation_index(
    source: ActivationSource,
    pressed: Option<usize>,
    current: Option<usize>,
) -> Option<usize> {
    match source {
        ActivationSource::Pointer { .. } => (pressed == current).then_some(current).flatten(),
        ActivationSource::Keyboard | ActivationSource::Accessibility => current,
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::tree_view::flatten::rebuild_flat_rows;
    use gfx_ui::input::MouseButton;

    #[test]
    fn hierarchy_keys_move_to_children_parents_and_toggle_branches() {
        let nodes = vec![TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::leaf("child", ())],
        )];
        let mut rows = Vec::new();
        rebuild_flat_rows(&nodes, 26.0, &mut rows);

        assert!(matches!(
            tree_key_command(&Key::Named(NamedKey::ArrowRight), Some(0), &rows, &nodes),
            Some(TreeKeyCommand::Move(1))
        ));
        assert!(matches!(
            tree_key_command(&Key::Named(NamedKey::ArrowLeft), Some(1), &rows, &nodes),
            Some(TreeKeyCommand::Move(0))
        ));
        assert!(matches!(
            tree_key_command(&Key::Named(NamedKey::ArrowLeft), Some(0), &rows, &nodes),
            Some(TreeKeyCommand::SetExpanded(_, false))
        ));
    }

    #[test]
    fn recycled_pointer_release_cannot_activate_a_different_row() {
        let pointer = ActivationSource::Pointer {
            x: 0.0,
            y: 0.0,
            button: MouseButton::Left,
            modifiers: Default::default(),
        };

        assert_eq!(activation_index(pointer, Some(3), Some(3)), Some(3));
        assert_eq!(activation_index(pointer, Some(3), Some(8)), None);
        assert_eq!(
            activation_index(ActivationSource::Keyboard, None, Some(8)),
            Some(8)
        );
    }

    #[test]
    fn tree_activation_accepts_fresh_plain_enter_or_space_only() {
        assert!(is_tree_activation_key(
            &KeyInput::pressed(Key::Named(NamedKey::Enter)),
            ModifiersState::empty(),
        ));
        assert!(is_tree_activation_key(
            &KeyInput::pressed(Key::Named(NamedKey::Space)),
            ModifiersState::empty(),
        ));

        let repeating = KeyInput::pressed(Key::Named(NamedKey::Space)).repeat(true);
        assert!(!is_tree_activation_key(&repeating, ModifiersState::empty()));
        assert!(!is_tree_activation_key(
            &KeyInput::released(Key::Named(NamedKey::Enter)),
            ModifiersState::empty(),
        ));
        assert!(!is_tree_activation_key(
            &KeyInput::pressed(Key::Named(NamedKey::Enter)),
            ModifiersState::CONTROL,
        ));
    }
}
