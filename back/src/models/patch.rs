//! Deserializers for PATCH bodies, where an absent field and a `null` field mean
//! different things.
//!
//! - A **nullable** column is read as `Option<Option<T>>`, with
//!   `#[serde(default, deserialize_with = "patch::nullable")]`:
//!   absent → `None` (kept), `null` → `Some(None)` (cleared), a value → `Some(Some(v))`.
//! - A **NOT NULL** column is read as `Option<T>`, with
//!   `#[serde(default, deserialize_with = "patch::non_null")]`:
//!   absent → `None` (kept), a value → `Some(v)`, `null` → an error, so the `Json`
//!   extractor answers `422` instead of silently ignoring the `null`.
//!
//! `default` is required: `deserialize_with` is only called when the field is present.

use serde::{de::Error, Deserialize, Deserializer};

/// Reads a field of a nullable column: present fields are wrapped in `Some`, so a
/// `null` becomes `Some(None)` and stays distinct from an absent field (`None`).
pub fn nullable<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Reads a field of a NOT NULL column, refusing `null`.
pub fn non_null<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    match Option::<T>::deserialize(deserializer)? {
        Some(value) => Ok(Some(value)),
        None => Err(D::Error::custom(
            "this field cannot be null; omit it to keep the current value",
        )),
    }
}

/// Splits a nullable PATCH field into the two SQL parameters of
/// `CASE WHEN <present> THEN <value> ELSE <column> END`.
pub fn sql_parts<T: Clone>(field: &Option<Option<T>>) -> (bool, Option<T>) {
    (field.is_some(), field.clone().flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Deserialize)]
    struct Body {
        #[serde(default, deserialize_with = "nullable")]
        notes: Option<Option<String>>,
        #[serde(default, deserialize_with = "non_null")]
        name: Option<String>,
    }

    /// Given absent, null and set fields, when deserialized, then the three cases differ.
    #[test]
    fn nullable_distinguishes_absent_null_and_value() {
        let absent: Body = serde_json::from_value(json!({})).unwrap();
        assert_eq!(absent.notes, None);
        let null: Body = serde_json::from_value(json!({ "notes": null })).unwrap();
        assert_eq!(null.notes, Some(None));
        let set: Body = serde_json::from_value(json!({ "notes": "x" })).unwrap();
        assert_eq!(set.notes, Some(Some("x".to_string())));
    }

    /// Given a NOT NULL field, when absent it is `None`, when set it is read, and
    /// when `null` the body is rejected.
    #[test]
    fn non_null_rejects_null() {
        let absent: Body = serde_json::from_value(json!({})).unwrap();
        assert_eq!(absent.name, None);
        let set: Body = serde_json::from_value(json!({ "name": "Leg day" })).unwrap();
        assert_eq!(set.name.as_deref(), Some("Leg day"));
        let err = serde_json::from_value::<Body>(json!({ "name": null })).unwrap_err();
        assert!(err.to_string().contains("cannot be null"), "{err}");
    }

    /// Given each case, when split for SQL, then `present` says whether to write.
    #[test]
    fn sql_parts_maps_each_case() {
        assert_eq!(sql_parts::<i32>(&None), (false, None));
        assert_eq!(sql_parts::<i32>(&Some(None)), (true, None));
        assert_eq!(sql_parts(&Some(Some(3))), (true, Some(3)));
    }
}
