use std::collections::VecDeque;
use std::future::Future;

use futures_util::{stream, Stream};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Result;

/// Query parameter structs of paginated endpoints.
pub trait Pageable {
    /// Set `cursor` (cursor lists).
    fn set_cursor(&mut self, cursor: String);
    /// Set `page` (page lists).
    fn set_page(&mut self, page: i64);
}

/// Items plus what to fetch next, for both list shapes:
/// `{"items", "nextCursor"}` and `{"data", "pagination": {"page", "totalPages"}}`.
pub(crate) enum Next {
    Cursor(String),
    Page(i64),
    Done,
}

pub(crate) fn split_page(mut page: Value) -> (Vec<Value>, Next) {
    let items = match page.get_mut("items").map(Value::take) {
        Some(Value::Array(v)) => v,
        _ => match page.get_mut("data").map(Value::take) {
            Some(Value::Array(v)) => v,
            _ => Vec::new(),
        },
    };
    if let Some(c) = page
        .get("nextCursor")
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
    {
        return (items, Next::Cursor(c.to_string()));
    }
    if let Some(p) = page.get("pagination") {
        let cur = p.get("page").and_then(Value::as_i64).unwrap_or(1);
        let total = p.get("totalPages").and_then(Value::as_i64).unwrap_or(0);
        if !items.is_empty() && cur < total {
            return (items, Next::Page(cur + 1));
        }
    }
    (items, Next::Done)
}

pub(crate) fn paginate<'a, P, T, F, Fut>(params: P, fetch: F) -> impl Stream<Item = Result<T>> + 'a
where
    P: Pageable + Clone + 'a,
    T: DeserializeOwned + 'a,
    F: Fn(P) -> Fut + 'a,
    Fut: Future<Output = Result<Value>> + 'a,
{
    let state = (Some(params), VecDeque::<Value>::new(), fetch);
    stream::try_unfold(state, |(mut next, mut buf, fetch)| async move {
        loop {
            if let Some(v) = buf.pop_front() {
                let item: T = serde_json::from_value(v)?;
                return Ok(Some((item, (next, buf, fetch))));
            }
            let Some(p) = next.take() else {
                return Ok(None);
            };
            let (items, n) = split_page(fetch(p.clone()).await?);
            buf.extend(items);
            next = match n {
                Next::Cursor(c) => Some({
                    let mut q = p;
                    q.set_cursor(c);
                    q
                }),
                Next::Page(pg) => Some({
                    let mut q = p;
                    q.set_page(pg);
                    q
                }),
                Next::Done => None,
            };
        }
    })
}
