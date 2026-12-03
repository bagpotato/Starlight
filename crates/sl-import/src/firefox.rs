//! Firefox `places.sqlite` bookmarks and history importer.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use sl_core::{BookmarkImport, Transition};

use crate::error::Result;
use crate::model::{ImportOptions, ImportReport};
use crate::sqlite_copy::TempSqliteCopy;
use crate::time::firefox_us_to_unix_ms;
use crate::{BookmarkAccumulator, HistoryWriter, ImportControl, PendingVisit, StoreAccess, truncate_title};

const FIREFOX_ROOT_GUIDS: &[(&str, &str)] = &[
    ("menu________", "Bookmarks Menu"),
    ("toolbar_____", "Bookmarks Toolbar"),
    ("unfiled_____", "Other Bookmarks"),
    ("mobile______", "Mobile Bookmarks"),
];

const KIND_BOOKMARK: i64 = 1;
const KIND_FOLDER: i64 = 2;
const KIND_SEPARATOR: i64 = 3;

struct RawBookmarkRow {
    id: i64,
    parent: i64,
    kind: i64,
    title: Option<String>,
    guid: Option<String>,
    date_added: Option<i64>,
    url: Option<String>,
}

pub(crate) fn import_profile_data(
    store: &dyn StoreAccess,
    target_profile_id: &str,
    profile_dir: &Path,
    options: &ImportOptions,
    ctl: &ImportControl<'_>,
    report: &mut ImportReport,
) -> Result<()> {
    let places_path = profile_dir.join("places.sqlite");
    let copy = match TempSqliteCopy::open_readonly(&places_path) {
        Ok(c) => c,
        Err(err) => {
            if options.scope.bookmarks {
                report.errors.push(format!("bookmarks: {err}"));
            }
            if options.scope.history {
                report.errors.push(format!("history: {err}"));
            }
            return Ok(());
        }
    };

    if options.scope.bookmarks {
        ctl.report(crate::ImportStage::Bookmarks, 0, None);
        import_bookmarks_from_conn(store, target_profile_id, copy.conn(), options, report)?;
        ctl.check()?;
    }
    if options.scope.history {
        import_history_from_conn(store, target_profile_id, copy.conn(), options, ctl, report)?;
    }
    Ok(())
}

fn import_bookmarks_from_conn(
    store: &dyn StoreAccess,
    target_profile_id: &str,
    conn: &rusqlite::Connection,
    options: &ImportOptions,
    report: &mut ImportReport,
) -> Result<()> {
    let mut stmt = match conn.prepare(
        "SELECT b.id, b.parent, b.type, b.title, b.guid, b.dateAdded, p.url
         FROM moz_bookmarks b
         LEFT JOIN moz_places p ON b.fk = p.id
         ORDER BY b.parent, b.position, b.id",
    ) {
        Ok(s) => s,
        Err(err) => {
            report.errors.push(format!("bookmarks: {err}"));
            return Ok(());
        }
    };

    let rows_iter = match stmt.query_map([], |r| {
        Ok(RawBookmarkRow {
            id: r.get(0)?,
            parent: r.get(1)?,
            kind: r.get(2)?,
            title: r.get(3)?,
            guid: r.get(4)?,
            date_added: r.get(5)?,
            url: r.get(6)?,
        })
    }) {
        Ok(it) => it,
        Err(err) => {
            report.errors.push(format!("bookmarks: {err}"));
            return Ok(());
        }
    };

    let mut rows = Vec::new();
    for item in rows_iter {
        match item {
            Ok(row) => rows.push(row),
            Err(err) => {
                report.errors.push(format!("bookmarks: {err}"));
                return Ok(());
            }
        }
    }

    let mut children_by_parent: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut root_indices: HashMap<String, usize> = HashMap::new();
    for (idx, row) in rows.iter().enumerate() {
        children_by_parent.entry(row.parent).or_default().push(idx);
        if let Some(guid) = row.guid.as_deref()
            && FIREFOX_ROOT_GUIDS.iter().any(|(g, _)| *g == guid)
        {
            root_indices.insert(guid.to_owned(), idx);
        }
    }

    let mut acc = BookmarkAccumulator::new(options);
    let mut tree = Vec::new();
    let mut visited_folders = HashSet::new();

    for &(guid, fallback_title) in FIREFOX_ROOT_GUIDS {
        let Some(&root_idx) = root_indices.get(guid) else {
            continue;
        };
        let root_id = rows[root_idx].id;
        let has_children = children_by_parent
            .get(&root_id)
            .is_some_and(|c| !c.is_empty());
        if !has_children {
            continue;
        }
        let root_title = rows[root_idx]
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_title);
        build_subtree_iterative(
            root_idx,
            root_title,
            &rows,
            &children_by_parent,
            &mut visited_folders,
            &mut acc,
            &mut tree,
        );
    }

    acc.commit(
        store,
        target_profile_id,
        tree,
        options.target_folder_name.as_deref(),
        report,
    )
}

enum BuildOp {
    Visit { idx: usize, depth: usize },
    FinishFolder { title: String, prev_len: usize },
}

fn build_subtree_iterative(
    root_idx: usize,
    root_title: &str,
    rows: &[RawBookmarkRow],
    children_by_parent: &HashMap<i64, Vec<usize>>,
    visited_folders: &mut HashSet<i64>,
    acc: &mut BookmarkAccumulator,
    out: &mut Vec<BookmarkImport>,
) {
    let root_id = rows[root_idx].id;
    if !visited_folders.insert(root_id) {
        return;
    }
    if !acc.reserve_folder(1) {
        acc.bookmarks_skipped += count_descendant_bookmarks(root_idx, rows, children_by_parent);
        return;
    }

    let root_prev_len = out.len();
    let mut ops = vec![BuildOp::FinishFolder {
        title: truncate_title(root_title),
        prev_len: root_prev_len,
    }];

    if let Some(child_indices) = children_by_parent.get(&root_id) {
        for &child_idx in child_indices.iter().rev() {
            ops.push(BuildOp::Visit {
                idx: child_idx,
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
            BuildOp::Visit { idx, depth } => {
                let row = &rows[idx];
                if row.guid.as_deref() == Some("tags________") || row.kind == KIND_SEPARATOR {
                    continue;
                }
                if row.kind == KIND_FOLDER {
                    if !visited_folders.insert(row.id) {
                        continue;
                    }
                    if !acc.reserve_folder(depth) {
                        acc.bookmarks_skipped +=
                            count_descendant_bookmarks(idx, rows, children_by_parent);
                        continue;
                    }
                    let title = row.title.as_deref().unwrap_or("");
                    let prev_len = out.len();
                    ops.push(BuildOp::FinishFolder {
                        title: truncate_title(title),
                        prev_len,
                    });
                    if let Some(child_indices) = children_by_parent.get(&row.id) {
                        for &child_idx in child_indices.iter().rev() {
                            ops.push(BuildOp::Visit {
                                idx: child_idx,
                                depth: depth + 1,
                            });
                        }
                    }
                } else if row.kind == KIND_BOOKMARK {
                    let url = row.url.as_deref().unwrap_or("");
                    let title = row.title.as_deref().unwrap_or("");
                    let added_at = row.date_added.and_then(firefox_us_to_unix_ms);
                    if let Some(bm) = acc.accept_bookmark(title, url, added_at, depth) {
                        out.push(bm);
                    }
                }
            }
        }
    }
}

fn count_descendant_bookmarks(
    root_idx: usize,
    rows: &[RawBookmarkRow],
    children_by_parent: &HashMap<i64, Vec<usize>>,
) -> usize {
    let mut skipped = 0usize;
    let mut seen = HashSet::new();
    let mut stack = vec![root_idx];
    while let Some(idx) = stack.pop() {
        let row = &rows[idx];
        if row.guid.as_deref() == Some("tags________") || row.kind == KIND_SEPARATOR {
            continue;
        }
        if row.kind == KIND_BOOKMARK {
            skipped += 1;
        } else if row.kind == KIND_FOLDER && seen.insert(row.id)
            && let Some(children) = children_by_parent.get(&row.id)
        {
            stack.extend(children.iter().copied());
        }
    }
    skipped
}

fn import_history_from_conn(
    store: &dyn StoreAccess,
    target_profile_id: &str,
    conn: &rusqlite::Connection,
    options: &ImportOptions,
    ctl: &ImportControl<'_>,
    report: &mut ImportReport,
) -> Result<()> {
    let limit = i64::try_from(options.max_history_rows).unwrap_or(i64::MAX);
    let total = conn
        .query_row(
            "SELECT COUNT(*) FROM moz_historyvisits v JOIN moz_places p ON v.place_id = p.id
             WHERE COALESCE(p.hidden, 0) = 0",
            [],
            |r| r.get::<_, i64>(0),
        )
        .ok()
        .map(|n| usize::try_from(n.clamp(0, limit)).unwrap_or(0));
    let mut stmt = match conn.prepare(
        "SELECT p.url, p.title, v.visit_date, v.visit_type
         FROM moz_historyvisits v
         JOIN moz_places p ON v.place_id = p.id
         WHERE COALESCE(p.hidden, 0) = 0
         ORDER BY v.visit_date DESC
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
        let visit_date_us: i64 = row.get(2).unwrap_or(0);
        let visit_type: i64 = row.get(3).unwrap_or(-1);

        writer.push(
            PendingVisit {
                url,
                title,
                visit_time_ms: firefox_us_to_unix_ms(visit_date_us),
                transition: map_firefox_transition(visit_type),
            },
            report,
        )?;
    }
    writer.flush(report)
}

fn map_firefox_transition(visit_type: i64) -> Transition {
    match visit_type {
        1 => Transition::Link,
        2 => Transition::Typed,
        3 => Transition::Bookmark,
        5 | 6 => Transition::Redirect,
        9 => Transition::Reload,
        _ => Transition::Other,
    }
}
