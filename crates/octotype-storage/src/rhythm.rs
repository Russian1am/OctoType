use super::*;
use octotype_core::rhythm::{Coach, Draft};

const PROFILE: &str = "rhythm.v1";
const DRAFT: &str = "calibration.draft";
pub enum CalibrationWrite {
    Pending(Draft),
    Complete(bool, Coach),
}

pub(super) fn get<T: serde::de::DeserializeOwned>(
    db: &Connection,
    p: u8,
    key: &str,
) -> Result<Option<T>> {
    let v: Option<String> = db
        .query_row(
            "SELECT value FROM settings WHERE profile=? AND key=? AND length(value)<1000000",
            params![p, key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
}
pub fn coach(db: &Connection, p: u8) -> Result<Option<Coach>> {
    Ok(get(db, p, PROFILE)?.filter(Coach::valid))
}
pub fn draft(db: &Connection) -> Result<Option<Draft>> {
    Ok(get::<Draft>(db, 0, DRAFT)?.filter(|d| {
        d.progress.valid()
            && d.progress.target.split_whitespace().count() == octotype_core::rhythm::balance::WORDS
    }))
}
pub(super) fn put(db: &Connection, p: u8, key: &str, value: &impl serde::Serialize) -> Result<()> {
    let json = serde_json::to_string(value)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    db.execute(
        "INSERT OR REPLACE INTO settings VALUES(?,?,?)",
        params![p, key, json],
    )?;
    Ok(())
}
pub(super) fn save(db: &Connection, p: u8, coach: &Coach) -> Result<()> {
    put(db, p, PROFILE, coach)
}
pub(super) fn calibration(db: &mut Connection, change: &CalibrationWrite) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match change {
        CalibrationWrite::Pending(d) => put(&tx, 0, DRAFT, d)?,
        CalibrationWrite::Complete(ru, c) => {
            save(&tx, *ru as u8, c)?;
            tx.execute("DELETE FROM settings WHERE key=?", [DRAFT])?;
        }
    }
    tx.commit()
}
