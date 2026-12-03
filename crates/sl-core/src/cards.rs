//! `cards` table. Cards are stored as their tagged JSON plus an indexed `kind`.
//!
//! Invariants kept here (S11 / L2): a group's `childLayout` only references cards of the
//! **same space**, never itself, and groups never form a cycle. Deleting or moving a card
//! removes it from every layout and group of its old space.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{Error, Result};
use crate::model::{Card, find_group_cycle, group_children, validate_card};
use crate::util::now_ms;

/// Card operations. Obtain with [`crate::Store::cards`].
pub struct Cards<'a> {
    pub(crate) conn: &'a Connection,
}

impl Cards<'_> {
    /// Inserts a card (with its own id, see [`Card::web`] etc.) into a space.
    /// A group's children must already be cards of that space (no cycles).
    pub fn insert(&self, space_id: &str, card: &Card) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        check_group(&tx, space_id, card)?;
        insert_card(&tx, space_id, card)?;
        tx.commit()?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Option<Card>> {
        let data: Option<String> =
            self.conn.query_row("SELECT data FROM cards WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        Ok(data.map(|d| serde_json::from_str(&d)).transpose()?)
    }

    pub fn require(&self, id: &str) -> Result<Card> {
        self.get(id)?.ok_or_else(|| Error::not_found("card", id))
    }

    /// Space that owns a card.
    pub fn space_of(&self, id: &str) -> Result<String> {
        self.conn
            .query_row("SELECT space_id FROM cards WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::not_found("card", id))
    }

    /// Cards of a space, in creation order.
    pub fn list(&self, space_id: &str) -> Result<Vec<Card>> {
        let mut st = self.conn.prepare("SELECT data FROM cards WHERE space_id = ?1 ORDER BY created_at, rowid")?;
        let rows: Vec<String> = st.query_map([space_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        rows.iter().map(|d| Ok(serde_json::from_str(d)?)).collect()
    }

    /// Replaces a card's content (matched by id). The kind may change.
    pub fn update(&self, card: &Card) -> Result<()> {
        validate_card(card)?;
        let tx = self.conn.unchecked_transaction()?;
        let space = Cards { conn: &tx }.space_of(card.id())?;
        check_group(&tx, &space, card)?;
        tx.execute(
            "UPDATE cards SET kind = ?2, data = ?3, updated_at = ?4 WHERE id = ?1",
            params![card.id(), card.kind(), serde_json::to_string(card)?, now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Moves a card to another space **of the same profile**, removing it from the old space's
    /// layouts and groups. A group moves together with its descendants. The caller places the
    /// card in the target layouts.
    pub fn move_to_space(&self, id: &str, space_id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let old = Cards { conn: &tx }.space_of(id)?;
        if old == space_id {
            return Ok(());
        }
        let profile_of = |sid: &str| -> Result<Option<String>> {
            Ok(tx.query_row("SELECT profile_id FROM spaces WHERE id = ?1", [sid], |r| r.get(0)).optional()?)
        };
        let target_profile = profile_of(space_id)?.ok_or_else(|| Error::not_found("space", space_id))?;
        if profile_of(&old)?.as_deref() != Some(target_profile.as_str()) {
            return Err(Error::InvalidInput("cards can only move between spaces of the same profile".into()));
        }
        let cards = load_space(&tx, &old)?;
        let moving = descendants_and_self(&cards, id);
        let now = now_ms();
        for m in &moving {
            tx.execute("UPDATE cards SET space_id = ?2, updated_at = ?3 WHERE id = ?1", params![m, space_id, now])?;
        }
        detach(&tx, &old, &moving)?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes a card, its widget state and its entries in every layout and group of its space.
    /// Deleting a group also deletes the descendants that are not referenced anywhere else
    /// (not in a top-level layout nor in another group), so no invisible orphans remain.
    pub fn delete(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let space = Cards { conn: &tx }.space_of(id)?;
        let cards = load_space(&tx, &space)?;
        let mut doomed: HashSet<String> = HashSet::from([id.to_owned()]);
        if cards.get(id).is_some_and(|c| matches!(c, Card::Group { .. })) {
            let in_layouts: HashSet<String> = crate::layouts::Layouts { conn: &tx }
                .all(&space)?
                .into_values()
                .flatten()
                .map(|it| it.i)
                .collect();
            let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
            for (gid, g) in &cards {
                for ch in group_children(g) {
                    parents.entry(ch).or_default().push(gid.as_str());
                }
            }
            // Fixed point: a descendant dies when every group referencing it dies.
            let mut stack = vec![id.to_owned()];
            while let Some(g) = stack.pop() {
                let Some(card) = cards.get(&g) else { continue };
                for ch in group_children(card) {
                    let orphan = !doomed.contains(ch)
                        && !in_layouts.contains(ch)
                        && parents.get(ch).is_some_and(|ps| ps.iter().all(|p| doomed.contains(*p)));
                    if orphan {
                        doomed.insert(ch.to_owned());
                        stack.push(ch.to_owned());
                    }
                }
            }
        }
        for d in &doomed {
            tx.execute("DELETE FROM cards WHERE id = ?1", [d])?;
            tx.execute("DELETE FROM widget_state WHERE instance_id = ?1", [d])?;
        }
        detach(&tx, &space, &doomed)?;
        tx.commit()?;
        Ok(())
    }
}

/// All cards of a space by id.
fn load_space(conn: &Connection, space_id: &str) -> Result<HashMap<String, Card>> {
    Ok(Cards { conn }.list(space_id)?.into_iter().map(|c| (c.id().to_owned(), c)).collect())
}

/// `id` plus every card reachable through group children (visited set: safe on bad data).
fn descendants_and_self(cards: &HashMap<String, Card>, id: &str) -> HashSet<String> {
    let mut seen = HashSet::from([id.to_owned()]);
    let mut stack = vec![id.to_owned()];
    while let Some(n) = stack.pop() {
        if let Some(c) = cards.get(&n) {
            for ch in group_children(c) {
                if seen.insert(ch.to_owned()) {
                    stack.push(ch.to_owned());
                }
            }
        }
    }
    seen
}

/// Validates a group being written into `space_id`: children exist in that space and the
/// resulting group graph has no cycle. No-op for other kinds.
fn check_group(conn: &Connection, space_id: &str, card: &Card) -> Result<()> {
    validate_card(card)?;
    if !matches!(card, Card::Group { .. }) {
        // A non-group replacing a group cannot create a cycle.
        return Ok(());
    }
    let mut cards = load_space(conn, space_id)?;
    cards.insert(card.id().to_owned(), card.clone());
    for ch in group_children(card) {
        if !cards.contains_key(ch) || ch == card.id() {
            return Err(Error::InvalidInput(format!(
                "group `{}` references `{ch}`, which is not a card of space `{space_id}`",
                card.id()
            )));
        }
    }
    let graph: HashMap<&str, Vec<&str>> = cards
        .iter()
        .filter(|(_, c)| matches!(c, Card::Group { .. }))
        .map(|(id, c)| (id.as_str(), group_children(c).collect()))
        .collect();
    if let Some(n) = find_group_cycle(&graph) {
        return Err(Error::InvalidInput(format!("group cycle through `{n}`")));
    }
    Ok(())
}

pub(crate) fn insert_card(conn: &Connection, space_id: &str, card: &Card) -> Result<()> {
    validate_card(card)?;
    let now = now_ms();
    conn.execute(
        "INSERT INTO cards (id, space_id, kind, data, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![card.id(), space_id, card.kind(), serde_json::to_string(card)?, now],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
            Error::InvalidInput(format!("cannot insert card `{}` into space `{space_id}`", card.id()))
        }
        e => e.into(),
    })?;
    Ok(())
}

/// Drops `ids` from all breakpoint layouts of `space_id` and from the `childLayout` of every
/// remaining group of that space (bumping only the layout versions that changed).
fn detach(conn: &Connection, space_id: &str, ids: &HashSet<String>) -> Result<()> {
    let layouts = crate::layouts::Layouts { conn };
    for (bp, mut items) in layouts.all(space_id)? {
        let before = items.len();
        items.retain(|it| !ids.contains(&it.i));
        if items.len() != before {
            layouts.save(space_id, bp, &items)?;
        }
    }
    let all = Cards { conn }.list(space_id)?;
    for mut card in all {
        if let Card::Group { child_layout, .. } = &mut card {
            let before = child_layout.len();
            child_layout.retain(|it| !ids.contains(&it.i));
            if child_layout.len() != before {
                conn.execute(
                    "UPDATE cards SET data = ?2, updated_at = ?3 WHERE id = ?1",
                    params![card.id(), serde_json::to_string(&card)?, now_ms()],
                )?;
            }
        }
    }
    Ok(())
}
