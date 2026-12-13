use super::{PageSize, RunCursor, RunListQuery, StateStore, StorageResult, run_listing};
use crate::engine::types::RunSummary;

/// Prune terminal runs older than `cutoff` by walking bounded newest-first
/// summary pages instead of loading the entire catalog into memory. Uses
/// O(page-size) memory. Delete-safe: the keyset cursor is anchored on
/// `(started, id)`, so removing an already-visited run does not shift the
/// position of later pages (IF-051). A page is only a list of candidates:
/// the store must confirm eligibility atomically with removal (IF-278).
pub(super) async fn prune_before_via_summary_pages<F>(
    store: &(impl StateStore + ?Sized),
    cutoff: jiff::Timestamp,
    delete_if_eligible: impl Fn(RunSummary) -> F,
) -> StorageResult<usize>
where
    F: Future<Output = StorageResult<bool>>,
{
    let page_size = PageSize::new(256)?;
    let mut removed = 0;
    let mut after: Option<RunCursor> = None;
    loop {
        let query = RunListQuery::new(None, after, page_size)?;
        let page = store.list_run_summaries_page(&query).await?;
        for summary in page.items {
            if summary.status.is_terminal() && run_listing::started_before(summary.started, cutoff)
            {
                #[cfg(test)]
                super::race_tests::pause().await;
                match delete_if_eligible(summary).await {
                    Ok(deleted) => removed += usize::from(deleted),
                    Err(error) if error.is_not_found() => {}
                    Err(error) => return Err(error),
                }
            }
        }
        match page.next {
            Some(cursor) => after = Some(cursor),
            None => return Ok(removed),
        }
    }
}
