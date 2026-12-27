use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct TypeaheadBuffer {
    query: String,
    last_input: Option<Instant>,
}

impl TypeaheadBuffer {
    pub(crate) fn reset(&mut self) {
        self.query.clear();
        self.last_input = None;
    }

    pub(crate) fn find(
        &mut self,
        text: &str,
        now: Instant,
        timeout: Duration,
        current: Option<usize>,
        search_texts: &[String],
        is_enabled: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        self.find_indexed(
            text,
            now,
            timeout,
            current,
            search_texts.len(),
            |index, query| search_texts[index].starts_with(query),
            is_enabled,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn find_indexed(
        &mut self,
        text: &str,
        now: Instant,
        timeout: Duration,
        current: Option<usize>,
        count: usize,
        mut matches_prefix: impl FnMut(usize, &str) -> bool,
        is_enabled: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        let chunk = text.to_lowercase();
        if chunk.is_empty() {
            return None;
        }
        let within_timeout = self
            .last_input
            .is_some_and(|last| now.saturating_duration_since(last) <= timeout);
        let candidate = if within_timeout {
            format!("{}{}", self.query, chunk)
        } else {
            chunk.clone()
        };
        self.last_input = Some(now);

        // Desktop selection controls treat repeated single-character input as cycling even when
        // the repeated prefix happens to match one option (for example "aa" and "AAPL").
        let repeated_character = chunk.chars().count() == 1
            && candidate
                .chars()
                .next()
                .is_some_and(|first| candidate.chars().all(|character| character == first));
        let candidate = if repeated_character {
            chunk.clone()
        } else {
            candidate
        };
        let has_distinct_fallback = candidate != chunk;

        if let Some(index) =
            find_prefix_indexed(&candidate, current, count, &mut matches_prefix, &is_enabled)
        {
            self.query = candidate;
            return Some(index);
        }
        // Retrying the newest chunk makes repeated letters cycle and lets a failed prefix begin a
        // fresh search without waiting for the timeout. A fresh query already searched that exact
        // chunk, so scanning it again would double the work for large virtual collections. This
        // condition removes the redundant root path rather than imposing a collection-size guard.
        self.query = chunk;
        if has_distinct_fallback {
            find_prefix_indexed(&self.query, current, count, matches_prefix, is_enabled)
        } else {
            None
        }
    }
}

fn find_prefix_indexed(
    query: &str,
    current: Option<usize>,
    count: usize,
    mut matches_prefix: impl FnMut(usize, &str) -> bool,
    is_enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let start = current
        .filter(|index| *index < count)
        .map_or(0, |index| (index + 1) % count);
    (0..count)
        .map(|offset| (start + offset) % count)
        .find(|index| is_enabled(*index) && matches_prefix(*index, query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulates_prefixes_cycles_repeated_letters_and_resets_after_timeout() {
        let rows = vec!["apple".into(), "apricot".into(), "banana".into()];
        let availability = [true, true, true];
        let start = Instant::now();
        let timeout = Duration::from_millis(500);
        let mut buffer = TypeaheadBuffer::default();

        assert_eq!(
            buffer.find("a", start, timeout, None, &rows, |index| availability
                [index]),
            Some(0)
        );
        assert_eq!(
            buffer.find(
                "p",
                start + Duration::from_millis(100),
                timeout,
                Some(0),
                &rows,
                |index| availability[index]
            ),
            Some(1)
        );
        assert_eq!(
            buffer.find(
                "a",
                start + Duration::from_millis(200),
                timeout,
                Some(1),
                &rows,
                |index| availability[index]
            ),
            Some(0)
        );
        assert_eq!(
            buffer.find(
                "b",
                start + Duration::from_millis(800),
                timeout,
                Some(0),
                &rows,
                |index| availability[index]
            ),
            Some(2)
        );
    }

    #[test]
    fn skips_disabled_matches() {
        let rows = vec!["apple".into(), "apricot".into()];
        let availability = [false, true];
        assert_eq!(
            TypeaheadBuffer::default().find(
                "a",
                Instant::now(),
                Duration::from_secs(1),
                None,
                &rows,
                |index| availability[index],
            ),
            Some(1)
        );
    }

    #[test]
    fn repeated_character_cycles_even_when_the_repeated_prefix_is_valid() {
        let rows = vec!["aapl".into(), "amzn".into()];
        let availability = [true, true];
        let start = Instant::now();
        let mut buffer = TypeaheadBuffer::default();

        assert_eq!(
            buffer.find("a", start, Duration::from_secs(1), None, &rows, |index| {
                availability[index]
            }),
            Some(0)
        );
        assert_eq!(
            buffer.find(
                "a",
                start + Duration::from_millis(100),
                Duration::from_secs(1),
                Some(0),
                &rows,
                |index| availability[index],
            ),
            Some(1)
        );
    }

    #[test]
    fn reset_starts_a_new_prefix_even_within_the_timeout() {
        let rows = vec!["alpha".into(), "beta".into()];
        let start = Instant::now();
        let mut buffer = TypeaheadBuffer::default();

        assert_eq!(
            buffer.find("a", start, Duration::from_secs(1), None, &rows, |_| true),
            Some(0)
        );
        buffer.reset();
        assert_eq!(
            buffer.find(
                "l",
                start + Duration::from_millis(10),
                Duration::from_secs(1),
                Some(0),
                &rows,
                |_| true,
            ),
            None
        );
    }

    #[test]
    fn indexed_search_does_not_require_materializing_all_search_strings() {
        let rows = ["alpha", "beta", "bravo"];
        let mut visits = 0;
        let found = TypeaheadBuffer::default().find_indexed(
            "b",
            Instant::now(),
            Duration::from_secs(1),
            None,
            rows.len(),
            |index, query| {
                visits += 1;
                rows[index].starts_with(query)
            },
            |_| true,
        );

        assert_eq!(found, Some(1));
        assert_eq!(visits, 2);
    }

    #[test]
    fn failed_fresh_query_scans_each_logical_item_only_once() {
        let mut visits = 0;
        let found = TypeaheadBuffer::default().find_indexed(
            "z",
            Instant::now(),
            Duration::from_secs(1),
            None,
            20_000,
            |_, _| {
                visits += 1;
                false
            },
            |_| true,
        );

        assert_eq!(found, None);
        assert_eq!(visits, 20_000);
    }
}
