use std::{
    collections::HashSet,
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::semantics::{AutomationNodeId, AutomationSnapshot};
use fxhash::FxHashMap;

use super::{AutomationFailureArtifacts, AutomationScenario, AutomationStepReport};
use crate::window::automation::{
    AutomationActionReport, UiAutomation,
    trace::{AutomationActionOutcome, AutomationTrace},
};

static ARTIFACT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl AutomationScenario {
    pub(super) async fn capture_failure(
        &self,
        automation: &UiAutomation,
        trace: &AutomationTrace,
        failed_step: &str,
        source: &anyhow::Error,
        completed_steps: &[AutomationStepReport],
    ) -> AutomationFailureArtifacts {
        let mut artifacts = AutomationFailureArtifacts::default();

        // A timed-out step can leave a button or key pressed. Input cleanup must not depend on
        // the artifact filesystem being writable, otherwise later scenarios inherit that state.
        match tokio::time::timeout(self.artifact_timeout, automation.reset_input()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => artifacts
                .capture_errors
                .push(format!("could not reset synthetic input: {error}")),
            Err(_) => artifacts
                .capture_errors
                .push(format!("input reset exceeded {:?}", self.artifact_timeout)),
        }

        let directory = failure_directory(&self.artifact_root, &self.name);
        if let Err(error) = std::fs::create_dir_all(&directory) {
            artifacts.capture_errors.push(format!(
                "could not create artifact directory {}: {error}",
                directory.display()
            ));
            return artifacts;
        }
        artifacts.directory = Some(directory.clone());

        let failure_path = directory.join("failure.txt");
        match std::fs::write(
            &failure_path,
            format!(
                "scenario: {}\nfailed step: {failed_step}\nerror: {source:#}\n",
                self.name
            ),
        ) {
            Ok(()) => artifacts.failure_report = Some(failure_path),
            Err(error) => artifacts
                .capture_errors
                .push(format!("could not write failure report: {error}")),
        }

        match tokio::time::timeout(self.artifact_timeout, automation.semantics_snapshot()).await {
            Ok(Ok(snapshot)) => {
                let path = directory.join("semantics.txt");
                match std::fs::write(&path, format_semantic_snapshot(&snapshot)) {
                    Ok(()) => artifacts.semantic_snapshot = Some(path),
                    Err(error) => artifacts
                        .capture_errors
                        .push(format!("could not write semantic snapshot: {error}")),
                }
            }
            Ok(Err(error)) => artifacts
                .capture_errors
                .push(format!("could not capture semantic snapshot: {error}")),
            Err(_) => artifacts.capture_errors.push(format!(
                "semantic snapshot exceeded {:?}",
                self.artifact_timeout
            )),
        }

        match tokio::time::timeout(self.artifact_timeout, automation.screenshot_full()).await {
            Ok(Ok(screenshot)) => {
                let path = directory.join("screenshot.png");
                match screenshot.save(&path) {
                    Ok(()) => artifacts.screenshot = Some(path),
                    Err(error) => artifacts
                        .capture_errors
                        .push(format!("could not save screenshot: {error}")),
                }
            }
            Ok(Err(error)) => artifacts
                .capture_errors
                .push(format!("could not capture screenshot: {error}")),
            Err(_) => artifacts
                .capture_errors
                .push(format!("screenshot exceeded {:?}", self.artifact_timeout)),
        }

        let actions = trace.reports();
        let action_path = directory.join("actions.log");
        match std::fs::write(
            &action_path,
            format_action_log(&self.name, failed_step, source, completed_steps, &actions),
        ) {
            Ok(()) => artifacts.action_log = Some(action_path),
            Err(error) => artifacts
                .capture_errors
                .push(format!("could not write action log: {error}")),
        }
        artifacts
    }
}

fn failure_directory(root: &Path, scenario: &str) -> PathBuf {
    let timestamp = artifact_timestamp(SystemTime::now());
    let sequence = ARTIFACT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    root.join(sanitize_name(scenario))
        .join(format!("run-{timestamp}-{}-{sequence}", std::process::id()))
}

/// Keep the real signed clock value; pre-epoch clocks are valid artifact identifiers.
fn artifact_timestamp(time: SystemTime) -> String {
    match time.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_nanos().to_string(),
        Err(before_epoch) => format!("-{}", before_epoch.duration().as_nanos()),
    }
}

fn sanitize_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() || matches!(sanitized.as_str(), "." | "..") {
        String::from("scenario")
    } else {
        sanitized
    }
}

fn format_action_log(
    scenario: &str,
    failed_step: &str,
    source: &anyhow::Error,
    completed_steps: &[AutomationStepReport],
    actions: &[AutomationActionReport],
) -> String {
    let mut output = format!(
        "scenario: {scenario}\nfailed step: {failed_step}\nerror: {source:#}\n\ncompleted steps:\n"
    );
    for step in completed_steps {
        let _ = writeln!(output, "  PASS {:?}", step.name);
    }
    output.push_str("\nactions:\n");
    for action in actions {
        let outcome = match &action.outcome {
            AutomationActionOutcome::InFlight => String::from("in flight"),
            AutomationActionOutcome::Queued => String::from("queued"),
            AutomationActionOutcome::Completed(summary) => format!("ok: {summary}"),
            AutomationActionOutcome::Failed(error) => format!("error: {error}"),
            AutomationActionOutcome::Abandoned => String::from("completion abandoned"),
        };
        let _ = writeln!(
            output,
            "  #{:04} {:?} {:?} -> {}",
            action.sequence, action.step, action.action, outcome
        );
    }
    output
}

fn format_semantic_snapshot(snapshot: &AutomationSnapshot) -> String {
    let mut output = format!(
        "idle: {}\nroots: {}\nnodes: {}\n",
        snapshot.idle,
        snapshot.roots.len(),
        snapshot.nodes.len()
    );
    let nodes: FxHashMap<_, _> = snapshot.nodes.iter().map(|node| (node.id, node)).collect();
    let mut visited = HashSet::with_capacity(snapshot.nodes.len());
    for root in &snapshot.roots {
        format_semantic_node(&nodes, *root, 0, &mut visited, &mut output);
    }
    for node in &snapshot.nodes {
        if !visited.contains(&node.id.as_u64()) {
            format_semantic_node(&nodes, node.id, 0, &mut visited, &mut output);
        }
    }
    output
}

fn format_semantic_node(
    nodes: &FxHashMap<AutomationNodeId, &crate::semantics::AutomationNode>,
    id: AutomationNodeId,
    depth: usize,
    visited: &mut HashSet<u64>,
    output: &mut String,
) {
    if !visited.insert(id.as_u64()) {
        let _ = writeln!(
            output,
            "{}- node={} <cycle>",
            "  ".repeat(depth),
            id.as_u64()
        );
        return;
    }
    let Some(node) = nodes.get(&id) else {
        let _ = writeln!(
            output,
            "{}- node={} <missing>",
            "  ".repeat(depth),
            id.as_u64()
        );
        return;
    };
    let _ = writeln!(
        output,
        "{}- node={} role={:?} orientation={:?} automation_id={:?} name={:?} value={:?} numeric_range={:?} bounds=({}, {}, {}, {}) enabled={} focused={} invokable={} clickable={} checked={:?} pressed={:?} selected={:?} expanded={:?} expandable={} active_descendant={:?} item_count={:?} index_scrollable={} clips_children={} modal={} controls={:?} labelled_by={:?} described_by={:?} error_message={:?} read_only={:?} required={:?} multiline={:?} has_popup={:?} multiselectable={:?}",
        "  ".repeat(depth),
        id.as_u64(),
        node.role,
        node.orientation,
        node.automation_id,
        node.name,
        node.value,
        node.numeric_range,
        node.bounds.x,
        node.bounds.y,
        node.bounds.width,
        node.bounds.height,
        !node.disabled,
        node.focused,
        node.invokable,
        node.clickable,
        node.checked,
        node.pressed,
        node.selected,
        node.expanded,
        node.expandable,
        node.active_descendant.map(AutomationNodeId::as_u64),
        node.item_count,
        node.index_scrollable,
        node.clips_children,
        node.modal,
        node.controls,
        node.labelled_by,
        node.described_by,
        node.error_message,
        node.read_only,
        node.required,
        node.multiline,
        node.has_popup,
        node.multiselectable
    );
    for child in &node.children {
        format_semantic_node(nodes, *child, depth + 1, visited, output);
    }
}

#[cfg(test)]
mod tests {
    use crate::semantics::{AutomationBounds, AutomationNode, SemanticOrientation, SemanticRole};

    use super::*;

    #[test]
    fn artifact_timestamps_preserve_epoch_and_both_sides_without_a_default_value() {
        let tick = std::time::Duration::from_secs(1);
        assert_eq!(artifact_timestamp(UNIX_EPOCH), "0");
        assert_eq!(artifact_timestamp(UNIX_EPOCH + tick), "1000000000");
        assert_eq!(artifact_timestamp(UNIX_EPOCH - tick), "-1000000000");
        let root = Path::new("artifacts");
        assert_ne!(
            failure_directory(root, "same"),
            failure_directory(root, "same")
        );
    }

    #[test]
    fn artifact_names_are_safe_and_semantic_dump_preserves_hierarchy() {
        assert_eq!(sanitize_name("tabs / smoke:test"), "tabs___smoke_test");
        assert_eq!(sanitize_name(".."), "scenario");
        let root = AutomationNodeId(1);
        let child = AutomationNodeId(2);
        let node = |id, parent, children| AutomationNode {
            visible: true,
            url: None,
            id,
            parent,
            children,
            active_descendant: None,
            controls: Vec::new(),
            labelled_by: Vec::new(),
            described_by: Vec::new(),
            error_message: None,
            read_only: None,
            required: None,
            multiline: None,
            current_page: None,
            has_popup: None,
            multiselectable: None,
            heading_level: None,
            clips_children: false,
            modal: false,
            automation_id: None,
            role: SemanticRole::List,
            orientation: Some(SemanticOrientation::Horizontal),
            name: None,
            value: None,
            numeric_range: None,
            value_settable: false,
            bounds: AutomationBounds::new(0.0, 0.0, 10.0, 10.0),
            focused: false,
            disabled: false,
            focusable: false,
            invokable: false,
            clickable: false,
            checked: None,
            pressed: None,
            indeterminate: None,
            invalid: None,
            selected: None,
            expanded: None,
            expandable: false,
            item_count: None,
            index_scrollable: false,
        };
        let mut snapshot = AutomationSnapshot {
            idle: true,
            roots: vec![root],
            nodes: vec![
                node(root, None, vec![child]),
                node(child, Some(root), vec![]),
            ],
        };

        let dump = format_semantic_snapshot(&snapshot);
        assert!(dump.contains("- node=1"));
        assert!(dump.contains("  - node=2"));
        assert!(dump.contains("orientation=Some(Horizontal)"));
        assert!(dump.contains("active_descendant=None"));
        for required in [Some(true), Some(false), None] {
            snapshot.nodes[1].required = required;
            assert!(
                format_semantic_snapshot(&snapshot).contains(&format!("required={required:?}"))
            );
        }

        for multiple in [Some(true), Some(false), None] {
            snapshot.nodes[1].multiselectable = multiple;
            assert!(
                format_semantic_snapshot(&snapshot)
                    .contains(&format!("multiselectable={multiple:?}"))
            );
        }
        let artifacts = AutomationFailureArtifacts {
            directory: Some(PathBuf::from("target/artifacts/run-1")),
            capture_errors: vec![String::from("screenshot timed out")],
            ..Default::default()
        };
        let summary = artifacts.to_string();
        assert!(summary.contains("target/artifacts/run-1"));
        assert!(summary.contains("screenshot timed out"));
    }
}
