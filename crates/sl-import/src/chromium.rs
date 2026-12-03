//! Chromium (`Chrome`, `Edge`) bookmarks JSON and `History` SQLite importers.

use std::path::Path;

use serde_json::{Map, Number, Value};
use sl_core::{BookmarkImport, Transition};

use crate::error::Result;
use crate::model::{ImportOptions, ImportReport};
use crate::sqlite_copy::TempSqliteCopy;
use crate::time::chromium_us_to_unix_ms;
use crate::{BookmarkAccumulator, HistoryWriter, ImportControl, PendingVisit, StoreAccess, truncate_title};

const ROOT_KEYS: &[(&str, &str)] = &[
    ("bookmark_bar", "Bookmarks bar"),
    ("other", "Other bookmarks"),
    ("synced", "Mobile bookmarks"),
];

pub(crate) fn import_bookmarks(
    store: &dyn StoreAccess,
    target_profile_id: &str,
    profile_dir: &Path,
    options: &ImportOptions,
    report: &mut ImportReport,
) -> Result<()> {
    let bookmarks_path = profile_dir.join("Bookmarks");
    let raw = match crate::read_bounded_utf8(&bookmarks_path, crate::MAX_BOOKMARKS_BYTES) {
        Ok(s) => s,
        Err(err) => {
            report.errors.push(format!("bookmarks: {err}"));
            return Ok(());
        }
    };
    let json: Value = match parse_json_iterative(&raw) {
        Ok(v) => v,
        Err(err) => {
            report.errors.push(format!("bookmarks: {err}"));
            return Ok(());
        }
    };
    let Some(roots) = json.get("roots").and_then(Value::as_object) else {
        report
            .errors
            .push("bookmarks: missing `roots` object in Chromium Bookmarks JSON".into());
        return Ok(());
    };

    let mut acc = BookmarkAccumulator::new(options);
    let mut tree = Vec::new();

    for &(key, fallback_title) in ROOT_KEYS {
        let Some(root_node) = roots.get(key) else {
            continue;
        };
        let has_children = root_node
            .get("children")
            .and_then(Value::as_array)
            .is_some_and(|c| !c.is_empty());
        if !has_children {
            continue;
        }
        let root_title = root_node
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_title);
        build_subtree_iterative(root_node, root_title, &mut acc, &mut tree);
    }

    acc.commit(
        store,
        target_profile_id,
        tree,
        options.target_folder_name.as_deref(),
        report,
    )
}

enum BuildOp<'a> {
    Visit { node: &'a Value, depth: usize },
    FinishFolder { title: String, prev_len: usize },
}

fn build_subtree_iterative(
    root_node: &Value,
    root_title: &str,
    acc: &mut BookmarkAccumulator,
    out: &mut Vec<BookmarkImport>,
) {
    if !acc.reserve_folder(1) {
        acc.bookmarks_skipped += count_descendant_urls(root_node);
        return;
    }

    let root_prev_len = out.len();
    let mut ops: Vec<BuildOp<'_>> = vec![BuildOp::FinishFolder {
        title: truncate_title(root_title),
        prev_len: root_prev_len,
    }];

    if let Some(children) = root_node.get("children").and_then(Value::as_array) {
        for child in children.iter().rev() {
            ops.push(BuildOp::Visit {
                node: child,
                depth: 2,
            });
        }
    }

    while let Some(op) = ops.pop() {
        match op {
            BuildOp::FinishFolder { title, prev_len } => {
                let children = out.split_off(prev_len);
                out.push(BookmarkImport::Folder { title, children });
            }
            BuildOp::Visit { node, depth } => {
                let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
                if node_type == "folder" {
                    if !acc.reserve_folder(depth) {
                        acc.bookmarks_skipped += count_descendant_urls(node);
                        continue;
                    }
                    let title = node
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let prev_len = out.len();
                    ops.push(BuildOp::FinishFolder {
                        title: truncate_title(title),
                        prev_len,
                    });
                    if let Some(children) = node.get("children").and_then(Value::as_array) {
                        for child in children.iter().rev() {
                            ops.push(BuildOp::Visit {
                                node: child,
                                depth: depth + 1,
                            });
                        }
                    }
                } else if node_type == "url" {
                    let url = node.get("url").and_then(Value::as_str).unwrap_or("");
                    let title = node
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let added_at = parse_chromium_timestamp(node.get("date_added"))
                        .and_then(chromium_us_to_unix_ms);
                    if let Some(bm) = acc.accept_bookmark(title, url, added_at, depth) {
                        out.push(bm);
                    }
                }
            }
        }
    }
}

fn count_descendant_urls(root: &Value) -> usize {
    let mut skipped = 0usize;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.get("type").and_then(Value::as_str) {
            Some("url") => skipped += 1,
            Some("folder") => {
                if let Some(children) = node.get("children").and_then(Value::as_array) {
                    stack.extend(children.iter());
                }
            }
            _ => {}
        }
    }
    skipped
}

fn parse_chromium_timestamp(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::String(s) => s.trim().parse::<i64>().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

pub(crate) fn import_history(
    store: &dyn StoreAccess,
    target_profile_id: &str,
    profile_dir: &Path,
    options: &ImportOptions,
    ctl: &ImportControl<'_>,
    report: &mut ImportReport,
) -> Result<()> {
    let history_path = profile_dir.join("History");
    let copy = match TempSqliteCopy::open_readonly(&history_path) {
        Ok(c) => c,
        Err(err) => {
            report.errors.push(format!("history: {err}"));
            return Ok(());
        }
    };

    let limit = i64::try_from(options.max_history_rows).unwrap_or(i64::MAX);
    let total = copy
        .conn()
        .query_row("SELECT COUNT(*) FROM visits", [], |r| r.get::<_, i64>(0))
        .ok()
        .map(|n| usize::try_from(n.clamp(0, limit)).unwrap_or(0));
    let mut stmt = match copy.conn().prepare(
        "SELECT u.url, u.title, v.visit_time, v.transition
         FROM visits v
         JOIN urls u ON v.url = u.id
         ORDER BY v.visit_time DESC
         LIMIT ?1",
    ) {
        Ok(s) => s,
        Err(err) => {
            report.errors.push(format!("history: {err}"));
            return Ok(());
        }
    };

    let mut rows = match stmt.query([limit]) {
        Ok(r) => r,
        Err(err) => {
            report.errors.push(format!("history: {err}"));
            return Ok(());
        }
    };

    let mut writer = HistoryWriter::new(store, target_profile_id, ctl, total);
    loop {
        let row = match rows.next() {
            Ok(Some(r)) => r,
            Ok(None) => break,
            Err(err) => {
                report.errors.push(format!("history: {err}"));
                break;
            }
        };
        let url: String = match row.get(0) {
            Ok(u) => u,
            Err(err) => {
                report.errors.push(format!("history row: {err}"));
                report.history_skipped += 1;
                continue;
            }
        };
        let title: Option<String> = row.get(1).unwrap_or(None);
        let visit_time_us: i64 = row.get(2).unwrap_or(0);
        let transition_raw: i64 = row.get(3).unwrap_or(-1);

        writer.push(
            PendingVisit {
                url,
                title,
                visit_time_ms: chromium_us_to_unix_ms(visit_time_us),
                transition: map_chromium_transition(transition_raw),
            },
            report,
        )?;
    }
    writer.flush(report)
}

fn map_chromium_transition(raw: i64) -> Transition {
    let bits = raw as u32;
    if bits & 0xC000_0000 != 0 {
        return Transition::Redirect;
    }
    if bits & 0x0100_0000 != 0 {
        return Transition::BackForward;
    }
    match bits & 0xFF {
        0 => Transition::Link,
        1 => Transition::Typed,
        2 => Transition::Bookmark,
        5 => Transition::Generated,
        6 => Transition::Other,
        7 => Transition::FormSubmit,
        8 => Transition::Reload,
        _ => Transition::Other,
    }
}

/// Iterative JSON parser supporting deeply nested Chromium bookmark trees beyond serde_json's
/// default 128 recursion limit while still capping container depth to avoid drop-time stack overflow.
fn parse_json_iterative(input: &str) -> std::result::Result<Value, String> {
    const MAX_JSON_DEPTH: usize = 1024;

    enum Container {
        Array(Vec<Value>),
        Object {
            map: Map<String, Value>,
            pending_key: Option<String>,
        },
    }

    enum Expect {
        RootValue,
        ArrayFirstOrEnd,
        ArrayValue,
        ObjectKeyOrEnd,
        ObjectKey,
        ObjectColon,
        ObjectValue,
        AfterValue,
    }

    let bytes = input.as_bytes();
    let mut pos = 0usize;
    let skip_ws = |pos: &mut usize| {
        while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t' | b'\r' | b'\n') {
            *pos += 1;
        }
    };

    let scan_string = |pos: &mut usize| -> std::result::Result<String, String> {
        let start = *pos;
        if bytes.get(*pos) != Some(&b'"') {
            return Err(format!("expected string at byte {start}"));
        }
        *pos += 1;
        let mut escaped = false;
        while *pos < bytes.len() {
            let b = bytes[*pos];
            *pos += 1;
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                return serde_json::from_str::<String>(&input[start..*pos])
                    .map_err(|e| format!("invalid string at byte {start}: {e}"));
            }
        }
        Err(format!("unterminated string starting at byte {start}"))
    };

    let mut stack: Vec<Container> = Vec::new();
    let mut root: Option<Value> = None;
    let mut state = Expect::RootValue;

    let attach = |stack: &mut [Container], root: &mut Option<Value>, val: Value| {
        match stack.last_mut() {
            None => *root = Some(val),
            Some(Container::Array(arr)) => arr.push(val),
            Some(Container::Object { map, pending_key }) => {
                if let Some(k) = pending_key.take() {
                    map.insert(k, val);
                }
            }
        }
    };

    loop {
        skip_ws(&mut pos);
        match state {
            Expect::AfterValue => {
                if stack.is_empty() {
                    return if pos == bytes.len() {
                        root.ok_or_else(|| "empty JSON input".to_owned())
                    } else {
                        Err(format!("trailing characters at byte {pos}"))
                    };
                }
                let Some(&b) = bytes.get(pos) else {
                    return Err("unexpected end of JSON input".to_owned());
                };
                match stack.last() {
                    Some(Container::Array(_)) => {
                        if b == b',' {
                            pos += 1;
                            state = Expect::ArrayValue;
                        } else if b == b']' {
                            pos += 1;
                            if let Some(Container::Array(arr)) = stack.pop() {
                                attach(&mut stack, &mut root, Value::Array(arr));
                            }
                        } else {
                            return Err(format!("expected `,` or `]` at byte {pos}"));
                        }
                    }
                    Some(Container::Object { .. }) => {
                        if b == b',' {
                            pos += 1;
                            state = Expect::ObjectKey;
                        } else if b == b'}' {
                            pos += 1;
                            if let Some(Container::Object { map, .. }) = stack.pop() {
                                attach(&mut stack, &mut root, Value::Object(map));
                            }
                        } else {
                            return Err(format!("expected `,` or `}}` at byte {pos}"));
                        }
                    }
                    None => unreachable!(),
                }
            }
            Expect::ObjectKeyOrEnd | Expect::ObjectKey => {
                let Some(&b) = bytes.get(pos) else {
                    return Err("unexpected end of JSON object".to_owned());
                };
                if matches!(state, Expect::ObjectKeyOrEnd) && b == b'}' {
                    pos += 1;
                    if let Some(Container::Object { map, .. }) = stack.pop() {
                        attach(&mut stack, &mut root, Value::Object(map));
                    }
                    state = Expect::AfterValue;
                    continue;
                }
                let key = scan_string(&mut pos)?;
                if let Some(Container::Object { pending_key, .. }) = stack.last_mut() {
                    *pending_key = Some(key);
                }
                state = Expect::ObjectColon;
            }
            Expect::ObjectColon => {
                if bytes.get(pos) != Some(&b':') {
                    return Err(format!("expected `:` at byte {pos}"));
                }
                pos += 1;
                state = Expect::ObjectValue;
            }
            Expect::RootValue | Expect::ArrayFirstOrEnd | Expect::ArrayValue | Expect::ObjectValue => {
                let Some(&b) = bytes.get(pos) else {
                    return Err("unexpected end of JSON input".to_owned());
                };
                if matches!(state, Expect::ArrayFirstOrEnd) && b == b']' {
                    pos += 1;
                    if let Some(Container::Array(arr)) = stack.pop() {
                        attach(&mut stack, &mut root, Value::Array(arr));
                    }
                    state = Expect::AfterValue;
                    continue;
                }
                match b {
                    b'{' => {
                        if stack.len() >= MAX_JSON_DEPTH {
                            return Err(format!("JSON nesting exceeds {MAX_JSON_DEPTH}"));
                        }
                        pos += 1;
                        stack.push(Container::Object {
                            map: Map::new(),
                            pending_key: None,
                        });
                        state = Expect::ObjectKeyOrEnd;
                    }
                    b'[' => {
                        if stack.len() >= MAX_JSON_DEPTH {
                            return Err(format!("JSON nesting exceeds {MAX_JSON_DEPTH}"));
                        }
                        pos += 1;
                        stack.push(Container::Array(Vec::new()));
                        state = Expect::ArrayFirstOrEnd;
                    }
                    b'"' => {
                        let s = scan_string(&mut pos)?;
                        attach(&mut stack, &mut root, Value::String(s));
                        state = Expect::AfterValue;
                    }
                    b't' if bytes[pos..].starts_with(b"true") => {
                        pos += 4;
                        attach(&mut stack, &mut root, Value::Bool(true));
                        state = Expect::AfterValue;
                    }
                    b'f' if bytes[pos..].starts_with(b"false") => {
                        pos += 5;
                        attach(&mut stack, &mut root, Value::Bool(false));
                        state = Expect::AfterValue;
                    }
                    b'n' if bytes[pos..].starts_with(b"null") => {
                        pos += 4;
                        attach(&mut stack, &mut root, Value::Null);
                        state = Expect::AfterValue;
                    }
                    b'-' | b'0'..=b'9' => {
                        let start = pos;
                        while pos < bytes.len()
                            && matches!(
                                bytes[pos],
                                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
                            )
                        {
                            pos += 1;
                        }
                        let num = serde_json::from_str::<Number>(&input[start..pos])
                            .map_err(|e| format!("invalid number at byte {start}: {e}"))?;
                        attach(&mut stack, &mut root, Value::Number(num));
                        state = Expect::AfterValue;
                    }
                    _ => return Err(format!("unexpected token at byte {pos}")),
                }
            }
        }
    }
}
