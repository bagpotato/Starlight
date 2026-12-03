//! `bookmarks` table: a per-profile tree of folders and bookmarks with ordered siblings.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::util::{like_pattern, new_id, now_ms};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum BookmarkKind {
    Folder,
    Bookmark,
}

impl BookmarkKind {
    fn as_str(self) -> &'static str {
        match self {
            BookmarkKind::Folder => "folder",
            BookmarkKind::Bookmark => "bookmark",
        }
    }
}

/// A bookmark or folder. `children` is filled only by [`Bookmarks::tree`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BookmarkNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: BookmarkKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub position: i64,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<BookmarkNode>,
}

/// Import format (Chrome/Edge/Firefox importers convert into this).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BookmarkImport {
    Folder {
        title: String,
        #[serde(default)]
        children: Vec<BookmarkImport>,
    },
    Bookmark {
        title: String,
        url: String,
        #[serde(default)]
        added_at: Option<i64>,
    },
}

/// Maximum folder nesting handled by [`Bookmarks::import`] and [`Bookmarks::tree`].
pub const MAX_BOOKMARK_DEPTH: usize = 64;
/// Maximum nodes in one [`Bookmarks::import`].
pub const MAX_BOOKMARK_IMPORT: usize = 100_000;

/// Bookmark operations. Obtain with [`crate::Store::bookmarks`].
pub struct Bookmarks<'a> {
    pub(crate) conn: &'a Connection,
}

const COLS: &str = "id, parent_id, kind, title, url, position, created_at";

fn row_to_node(r: &Row<'_>) -> rusqlite::Result<BookmarkNode> {
    let kind: String = r.get(2)?;
    Ok(BookmarkNode {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        kind: if kind == "folder" { BookmarkKind::Folder } else { BookmarkKind::Bookmark },
        title: r.get(3)?,
        url: r.get(4)?,
        position: r.get(5)?,
        created_at: r.get(6)?,
        children: Vec::new(),
    })
}

impl Bookmarks<'_> {
    /// Creates a folder. `position: None` appends at the end of `parent_id`.
    pub fn create_folder(
        &self,
        profile_id: &str,
        parent_id: Option<&str>,
        title: &str,
        position: Option<i64>,
    ) -> Result<BookmarkNode> {
        let tx = self.conn.unchecked_transaction()?;
        check_child_depth(&tx, parent_id, 1)?;
        let id = insert(&tx, profile_id, parent_id, BookmarkKind::Folder, title, None, position, None)?;
        tx.commit()?;
        self.require(&id)
    }

    /// Creates a bookmark. `position: None` appends at the end of `parent_id`.
    pub fn create_bookmark(
        &self,
        profile_id: &str,
        parent_id: Option<&str>,
        title: &str,
        url: &str,
        position: Option<i64>,
    ) -> Result<BookmarkNode> {
        let tx = self.conn.unchecked_transaction()?;
        check_child_depth(&tx, parent_id, 1)?;
        let id = insert(&tx, profile_id, parent_id, BookmarkKind::Bookmark, title, Some(url), position, None)?;
        tx.commit()?;
        self.require(&id)
    }

    pub fn get(&self, id: &str) -> Result<Option<BookmarkNode>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {COLS} FROM bookmarks WHERE id = ?1"), [id], row_to_node)
            .optional()?)
    }

    pub fn require(&self, id: &str) -> Result<BookmarkNode> {
        self.get(id)?.ok_or_else(|| Error::not_found("bookmark", id))
    }

    /// Direct children of `parent_id` (`None` = root), ordered.
    pub fn children(&self, profile_id: &str, parent_id: Option<&str>) -> Result<Vec<BookmarkNode>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM bookmarks WHERE profile_id = ?1 AND parent_id IS ?2 ORDER BY position"
        ))?;
        let rows = st.query_map(params![profile_id, parent_id], row_to_node)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// The whole tree of a profile (root-level nodes with nested `children`).
    pub fn tree(&self, profile_id: &str) -> Result<Vec<BookmarkNode>> {
        let mut st =
            self.conn.prepare(&format!("SELECT {COLS} FROM bookmarks WHERE profile_id = ?1 ORDER BY position"))?;
        let all: Vec<BookmarkNode> = st.query_map([profile_id], row_to_node)?.collect::<rusqlite::Result<_>>()?;
        let mut by_parent: std::collections::HashMap<Option<String>, Vec<BookmarkNode>> = Default::default();
        for n in all {
            by_parent.entry(n.parent_id.clone()).or_default().push(n);
        }
        // Iterative, bottom-up assembly (no recursion): collect folders in BFS order with their
        // depth, then attach children deepest-first. Folders deeper than MAX_BOOKMARK_DEPTH are
        // returned without children.
        let mut roots = by_parent.remove(&None).unwrap_or_default();
        let mut order: Vec<(Vec<usize>, String)> = Vec::new(); // (index path from roots, folder id)
        let mut queue: std::collections::VecDeque<(Vec<usize>, String)> = roots
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == BookmarkKind::Folder)
            .map(|(i, n)| (vec![i], n.id.clone()))
            .collect();
        let mut kids: std::collections::HashMap<String, Vec<BookmarkNode>> = Default::default();
        while let Some((path, id)) = queue.pop_front() {
            if path.len() >= MAX_BOOKMARK_DEPTH {
                continue;
            }
            let children = by_parent.remove(&Some(id.clone())).unwrap_or_default();
            for (i, c) in children.iter().enumerate() {
                if c.kind == BookmarkKind::Folder {
                    let mut p = path.clone();
                    p.push(i);
                    queue.push_back((p, c.id.clone()));
                }
            }
            kids.insert(id.clone(), children);
            order.push((path, id));
        }
        // Deepest first: a folder's children are complete before it is attached to its parent.
        for (_, id) in order.iter().rev() {
            let Some(mut children) = kids.remove(id) else { continue };
            for c in &mut children {
                if let Some(grand) = kids.remove(&c.id) {
                    c.children = grand;
                }
            }
            kids.insert(id.clone(), children);
        }
        for r in &mut roots {
            if let Some(children) = kids.remove(&r.id) {
                r.children = children;
            }
        }
        Ok(roots)
    }

    /// Bookmarks (not folders) whose title or URL contains `text`.
    pub fn search(&self, profile_id: &str, text: &str, limit: u32) -> Result<Vec<BookmarkNode>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM bookmarks WHERE profile_id = ?1 AND kind = 'bookmark'
             AND (title LIKE ?2 ESCAPE '\\' OR url LIKE ?2 ESCAPE '\\') ORDER BY title LIMIT ?3"
        ))?;
        let rows = st
            .query_map(
                params![profile_id, like_pattern(text), i64::from(limit.clamp(1, crate::history::MAX_QUERY_LIMIT))],
                row_to_node,
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Changes title and (for bookmarks) URL, with the same limits as creation.
    pub fn update(&self, id: &str, title: &str, url: Option<&str>) -> Result<()> {
        let node = self.require(id)?;
        if node.kind == BookmarkKind::Folder && url.is_some() {
            return Err(Error::InvalidInput("folders have no url".into()));
        }
        let url = if node.kind == BookmarkKind::Bookmark { url.or(node.url.as_deref()) } else { None };
        validate_fields(node.kind, title, url)?;
        self.conn.execute("UPDATE bookmarks SET title = ?2, url = ?3 WHERE id = ?1", params![id, title, url])?;
        Ok(())
    }

    /// Moves a node under `new_parent` at `position` (`None` = end). Rejects cycles.
    pub fn move_to(&self, id: &str, new_parent: Option<&str>, position: Option<i64>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let b = Bookmarks { conn: &tx };
        let node = b.require(id)?;
        let profile: String = tx.query_row("SELECT profile_id FROM bookmarks WHERE id = ?1", [id], |r| r.get(0))?;
        if let Some(p) = new_parent {
            check_folder(&tx, &profile, p)?;
            let cyclic: bool = tx.query_row(
                "WITH RECURSIVE anc(id) AS (SELECT ?1 UNION ALL
                   SELECT b.parent_id FROM bookmarks b JOIN anc ON b.id = anc.id WHERE b.parent_id IS NOT NULL)
                 SELECT EXISTS(SELECT 1 FROM anc WHERE id = ?2)",
                params![p, id],
                |r| r.get(0),
            )?;
            if cyclic {
                return Err(Error::InvalidInput("cannot move a folder into itself".into()));
            }
        }
        check_child_depth(&tx, new_parent, subtree_height(&tx, id)?)?;
        // Close the gap in the old parent.
        tx.execute(
            "UPDATE bookmarks SET position = position - 1 WHERE profile_id = ?1 AND parent_id IS ?2 AND position > ?3",
            params![profile, node.parent_id, node.position],
        )?;
        tx.execute("UPDATE bookmarks SET parent_id = NULL, position = -1 WHERE id = ?1", [id])?;
        let pos = open_slot(&tx, &profile, new_parent, position)?;
        tx.execute("UPDATE bookmarks SET parent_id = ?2, position = ?3 WHERE id = ?1", params![id, new_parent, pos])?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes a node (folders recursively).
    pub fn delete(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let node = Bookmarks { conn: &tx }.require(id)?;
        let profile: String = tx.query_row("SELECT profile_id FROM bookmarks WHERE id = ?1", [id], |r| r.get(0))?;
        tx.execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
        tx.execute(
            "UPDATE bookmarks SET position = position - 1 WHERE profile_id = ?1 AND parent_id IS ?2 AND position > ?3",
            params![profile, node.parent_id, node.position],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Imports a tree under `parent_id` (appended), atomically. Returns how many nodes were created.
    /// Iterative: nesting deeper than [`MAX_BOOKMARK_DEPTH`] or more than [`MAX_BOOKMARK_IMPORT`]
    /// nodes is rejected (`InvalidInput`) and nothing is written.
    pub fn import(&self, profile_id: &str, parent_id: Option<&str>, items: &[BookmarkImport]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut count = 0usize;
        // Depths are absolute: importing under a nested folder starts below it.
        let start = match parent_id {
            Some(p) => {
                check_folder(&tx, profile_id, p)?;
                folder_depth(&tx, p)? + 1
            }
            None => 1,
        };
        // Stack of (parent folder id, remaining siblings, depth).
        let mut stack: Vec<(Option<String>, std::slice::Iter<'_, BookmarkImport>, usize)> =
            vec![(parent_id.map(str::to_owned), items.iter(), start)];
        while let Some(top) = stack.last_mut() {
            let Some(it) = top.1.next() else {
                stack.pop();
                continue;
            };
            let (parent, depth) = (top.0.clone(), top.2);
            if depth > MAX_BOOKMARK_DEPTH {
                return Err(Error::InvalidInput(format!("bookmarks nested deeper than {MAX_BOOKMARK_DEPTH}")));
            }
            count += 1;
            if count > MAX_BOOKMARK_IMPORT {
                return Err(Error::InvalidInput(format!("more than {MAX_BOOKMARK_IMPORT} bookmarks")));
            }
            match it {
                BookmarkImport::Folder { title, children } => {
                    let id = insert(&tx, profile_id, parent.as_deref(), BookmarkKind::Folder, title, None, None, None)?;
                    stack.push((Some(id), children.iter(), depth + 1));
                }
                BookmarkImport::Bookmark { title, url, added_at } => {
                    insert(&tx, profile_id, parent.as_deref(), BookmarkKind::Bookmark, title, Some(url), None, *added_at)?;
                }
            }
        }
        tx.commit()?;
        Ok(count)
    }
}

/// Depth of node `id` (a root-level node is at depth 1).
fn folder_depth(conn: &Connection, id: &str) -> Result<usize> {
    let d: i64 = conn.query_row(
        "WITH RECURSIVE anc(id, d) AS (SELECT ?1, 1 UNION ALL
           SELECT b.parent_id, anc.d + 1 FROM bookmarks b JOIN anc ON b.id = anc.id
           WHERE b.parent_id IS NOT NULL AND anc.d <= ?2)
         SELECT MAX(d) FROM anc",
        params![id, MAX_BOOKMARK_DEPTH as i64 + 1],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(d).unwrap_or(usize::MAX))
}

/// Levels of the subtree rooted at `id` (1 for a bookmark or an empty folder).
fn subtree_height(conn: &Connection, id: &str) -> Result<usize> {
    let h: i64 = conn.query_row(
        "WITH RECURSIVE sub(id, h) AS (SELECT ?1, 1 UNION ALL
           SELECT b.id, sub.h + 1 FROM bookmarks b JOIN sub ON b.parent_id = sub.id WHERE sub.h <= ?2)
         SELECT MAX(h) FROM sub",
        params![id, MAX_BOOKMARK_DEPTH as i64 + 1],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(h).unwrap_or(usize::MAX))
}

/// Rejects placing a subtree of `height` levels under `parent` when its deepest node would
/// end up deeper than [`MAX_BOOKMARK_DEPTH`].
fn check_child_depth(conn: &Connection, parent: Option<&str>, height: usize) -> Result<()> {
    let base = match parent {
        Some(p) => folder_depth(conn, p)?,
        None => 0,
    };
    if base.saturating_add(height) > MAX_BOOKMARK_DEPTH {
        return Err(Error::InvalidInput(format!("bookmarks nested deeper than {MAX_BOOKMARK_DEPTH}")));
    }
    Ok(())
}

/// Title / URL limits shared by creation, import and update.
fn validate_fields(kind: BookmarkKind, title: &str, url: Option<&str>) -> Result<()> {
    if title.chars().count() > 1024 || url.is_some_and(|u| u.len() > crate::model::MAX_URL_LEN) {
        return Err(Error::InvalidInput("bookmark title or url too long".into()));
    }
    if kind == BookmarkKind::Bookmark && !url.is_some_and(crate::validate::is_web_url) {
        return Err(Error::InvalidInput("bookmark url must be a valid http(s) URL".into()));
    }
    Ok(())
}

fn check_folder(conn: &Connection, profile: &str, id: &str) -> Result<()> {
    let kind: Option<(String, String)> = conn
        .query_row("SELECT kind, profile_id FROM bookmarks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match kind {
        Some((k, p)) if k == "folder" && p == profile => Ok(()),
        Some(_) => Err(Error::InvalidInput(format!("`{id}` is not a folder of this profile"))),
        None => Err(Error::not_found("bookmark folder", id)),
    }
}

/// Makes room at `position` (clamped; `None` = end) among the parent's children and returns it.
fn open_slot(conn: &Connection, profile: &str, parent: Option<&str>, position: Option<i64>) -> Result<i64> {
    let len: i64 = conn.query_row(
        "SELECT COUNT(*) FROM bookmarks WHERE profile_id = ?1 AND parent_id IS ?2 AND position >= 0",
        params![profile, parent],
        |r| r.get(0),
    )?;
    let pos = position.map_or(len, |p| p.clamp(0, len));
    conn.execute(
        "UPDATE bookmarks SET position = position + 1 WHERE profile_id = ?1 AND parent_id IS ?2 AND position >= ?3",
        params![profile, parent, pos],
    )?;
    Ok(pos)
}

#[allow(clippy::too_many_arguments)]
fn insert(
    conn: &Connection,
    profile: &str,
    parent: Option<&str>,
    kind: BookmarkKind,
    title: &str,
    url: Option<&str>,
    position: Option<i64>,
    created_at: Option<i64>,
) -> Result<String> {
    if crate::profiles::Profiles::is_private(conn, profile)? {
        return Err(Error::InvalidInput("bookmarks are not stored in private profiles".into()));
    }
    if let Some(p) = parent {
        check_folder(conn, profile, p)?;
    }
    validate_fields(kind, title, url)?;
    let pos = open_slot(conn, profile, parent, position)?;
    let id = new_id();
    conn.execute(
        "INSERT INTO bookmarks (id, profile_id, parent_id, kind, title, url, position, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, profile, parent, kind.as_str(), title, url, pos, created_at.unwrap_or_else(now_ms)],
    )?;
    Ok(id)
}
