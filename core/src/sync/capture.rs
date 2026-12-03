//! Recording every change to the synced tables, whichever omatodo process makes it (the window, quick
//! entry, `omatodo add`, the notifier, the repeat engine). The triggers are TEMP: each connection
//! creates its own when it opens, so nothing is written to the database file unless data changes,
//! and they record only while sync is on (`sync_state.capture = '1'`) and not while other devices'
//! changes are being applied.

/// Synced fields of each table (everything a person can change; never `id`, `uid`, `reminded_on`).
pub const TASK_FIELDS: &[&str] = &[
    "title",
    "notes",
    "status",
    "start",
    "start_date",
    "idx",
    "today_idx",
    "stop_time",
    "trashed",
    "created",
    "modified",
    "kind",
    "project_id",
    "area_id",
    "heading_id",
    "deadline",
    "deadline_suppressed",
    "repeat_rule",
    "repeat_template_id",
    "reminder",
];
pub const AREA_FIELDS: &[&str] = &["title", "idx"];
pub const TAG_FIELDS: &[&str] = &["title", "idx"];
pub const CHECKLIST_FIELDS: &[&str] = &["task_id", "title", "done", "idx"];

/// `(table, entity name in change files, synced fields)` for every table whose rows have a `uid`.
pub const ITEM_TABLES: [(&str, &str, &[&str]); 4] = [
    ("task", "task", TASK_FIELDS),
    ("area", "area", AREA_FIELDS),
    ("tag", "tag", TAG_FIELDS),
    ("checklist_item", "checklist", CHECKLIST_FIELDS),
];

/// The entity name of tag links (`task_tag` rows), whose key is `"<task uid>:<tag uid>"`.
pub const LINK: &str = "link";

/// SQL functions the store registers on its connection: whether changes being written are other
/// devices' (not recorded) or automatic consequences (recorded as derived). Flags in memory, so
/// toggling them writes nothing.
pub const APPLYING_FN: &str = "omatodo_applying";
pub const DERIVED_FN: &str = "omatodo_derived";

const ON: &str = "(SELECT value FROM sync_state WHERE key = 'capture') = '1' AND omatodo_applying() = 0";
const DERIVED: &str = "omatodo_derived()";

/// The per-connection session flags and triggers; built once and run on every open, after the migrations.
pub fn session_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        let mut sql = String::new();
        for (table, entity, fields) in ITEM_TABLES {
            if table != "tag" {
                // A row created without an id gets a random one (tags are given theirs: their name).
                sql.push_str(&format!(
                    "CREATE TEMP TRIGGER IF NOT EXISTS uid_{table} AFTER INSERT ON main.{table} WHEN NEW.uid IS NULL
                     BEGIN UPDATE {table} SET uid = lower(hex(randomblob(16))) WHERE id = NEW.id; END;\n"
                ));
            }
            let changed: Vec<String> = fields
                .iter()
                .map(|f| {
                    let old = if *f == "notes" { "OLD.notes" } else { "NULL" };
                    format!("SELECT '{f}' AS f, {old} AS o WHERE OLD.{f} IS NOT NEW.{f}")
                })
                .collect();
            sql.push_str(&format!(
                "CREATE TEMP TRIGGER IF NOT EXISTS capture_{table}_insert AFTER INSERT ON main.{table} WHEN {ON}
                 BEGIN INSERT INTO outbox (entity, row_id, op, derived) VALUES ('{entity}', NEW.id, 'create', {DERIVED}); END;
                 CREATE TEMP TRIGGER IF NOT EXISTS capture_{table}_update AFTER UPDATE ON main.{table} WHEN {ON}
                 BEGIN INSERT INTO outbox (entity, row_id, field, op, old, derived)
                       SELECT '{entity}', NEW.id, f, 'update', o, {DERIVED} FROM ({}); END;
                 CREATE TEMP TRIGGER IF NOT EXISTS capture_{table}_delete AFTER DELETE ON main.{table} WHEN {ON}
                 BEGIN INSERT INTO outbox (entity, uid, op, derived) VALUES ('{entity}', OLD.uid, 'delete', {DERIVED}); END;\n",
                changed.join(" UNION ALL ")
            ));
        }
        sql.push_str(&format!(
            "CREATE TEMP TRIGGER IF NOT EXISTS capture_link_insert AFTER INSERT ON main.task_tag WHEN {ON}
             BEGIN INSERT INTO outbox (entity, row_id, op, derived) VALUES ('{LINK}', NEW.rowid, 'create', {DERIVED}); END;
             CREATE TEMP TRIGGER IF NOT EXISTS capture_link_delete AFTER DELETE ON main.task_tag WHEN {ON}
             BEGIN INSERT INTO outbox (entity, uid, op, derived) VALUES ('{LINK}',
                 (SELECT uid FROM task WHERE id = OLD.task_id) || ':' || (SELECT uid FROM tag WHERE id = OLD.tag_id),
                 'delete', {DERIVED}); END;\n"
        ));
        sql
    })
}
