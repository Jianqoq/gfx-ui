use std::cell::Cell;

/// Run one hook batch while distinguishing redraw work that already existed from work created by
/// the callbacks themselves. Only the latter invalidates the layout that was just computed and
/// therefore requires another attempt in the current stabilization transaction.
pub(super) fn observe<T, E>(
    redraw_signal: &Cell<bool>,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<(T, bool), E> {
    let pending_redraw = redraw_signal.replace(false);
    let result = run();
    let hook_requested_redraw = redraw_signal.get();
    redraw_signal.set(pending_redraw || hook_requested_redraw);
    result.map(|value| (value, hook_requested_redraw))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::observe;

    #[test]
    fn animation_redraw_is_not_attributed_to_a_noop_layout_hook() {
        // An animation tick runs before layout and has already invalidated this frame.
        let redraw_signal = Cell::new(true);

        let ((), hook_requested_redraw) = observe(&redraw_signal, || Ok::<_, ()>(())).unwrap();

        assert!(!hook_requested_redraw);
        assert!(redraw_signal.get());
    }

    #[test]
    fn redraw_raised_by_a_hook_is_attributed_and_preserved() {
        let redraw_signal = Cell::new(false);

        let ((), hook_requested_redraw) = observe(&redraw_signal, || {
            redraw_signal.set(true);
            Ok::<_, ()>(())
        })
        .unwrap();

        assert!(hook_requested_redraw);
        assert!(redraw_signal.get());
    }

    #[test]
    fn hook_error_does_not_discard_an_earlier_redraw_request() {
        let redraw_signal = Cell::new(true);

        assert!(observe(&redraw_signal, || Err::<(), _>("hook failed")).is_err());

        assert!(redraw_signal.get());
    }

    #[test]
    fn hook_error_preserves_the_redraw_raised_before_failure() {
        let redraw_signal = Cell::new(false);

        assert!(
            observe(&redraw_signal, || {
                redraw_signal.set(true);
                Err::<(), _>("hook failed")
            })
            .is_err()
        );

        assert!(redraw_signal.get());
    }
}
