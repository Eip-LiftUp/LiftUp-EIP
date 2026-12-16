//! Case-insensitive emails: normalization in the service, and the migration
//! `0010_case_insensitive_emails` that merges the duplicates already in the database.

use sqlx::{Executor, PgPool};
use uuid::Uuid;

use crate::{
    errors::AppError,
    models::user::LoginRequest,
    tests::common::{build_test_state, create_user_request, register_user, TEST_PASSWORD},
};

/// Version of the migration under test.
const MERGE_MIGRATION: i64 = 10;

/// Given an email with capitals and spaces, when the user registers, then it is stored
/// trimmed and lowercase.
#[sqlx::test]
async fn registration_stores_normalized_email(pool: PgPool) {
    let state = build_test_state(pool);

    let user = register_user(&state, "  Alice@Example.COM ", "alice").await;

    assert_eq!(user.email, "alice@example.com");
}

/// Given `alice@example.com`, when `ALICE@Example.com` registers, then `Conflict` is returned.
#[sqlx::test]
async fn registration_with_other_case_is_conflict(pool: PgPool) {
    let state = build_test_state(pool);
    register_user(&state, "alice@example.com", "alice").await;

    let result = state
        .user_service
        .create_user(create_user_request("ALICE@Example.com", "alice2", TEST_PASSWORD))
        .await;

    assert!(matches!(result, Err(AppError::Conflict(_))), "got {result:?}");
}

/// Given a user registered as `Alice@Example.com`, when they log in with another case
/// and spaces, then the login succeeds.
#[sqlx::test]
async fn login_ignores_email_case(pool: PgPool) {
    let state = build_test_state(pool);
    let created = register_user(&state, "Alice@Example.com", "alice").await;

    let user = state
        .user_service
        .login(LoginRequest { email: " aLiCe@EXAMPLE.com ".to_string(), password: TEST_PASSWORD.to_string() })
        .await
        .unwrap();

    assert_eq!(user.id, created.id);
}

/// Applies every migration whose version is lower than `MERGE_MIGRATION`, or only
/// `MERGE_MIGRATION` itself, the way `sqlx migrate` would (simple query protocol).
async fn apply_migrations(pool: &PgPool, only_merge: bool) {
    for migration in sqlx::migrate!("./migrations").iter() {
        let selected = if only_merge {
            migration.version == MERGE_MIGRATION
        } else {
            migration.version < MERGE_MIGRATION
        };
        if selected {
            pool.execute(&*migration.sql).await.unwrap();
        }
    }
}

/// Inserts a user directly in SQL, bypassing the service normalization (old data).
async fn insert_raw_user(
    pool: &PgPool,
    email: &str,
    created_at: &str,
    onboarding_completed: bool,
    display_name: Option<&str>,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (email, username, password_hash, created_at, onboarding_completed, display_name)
         VALUES ($1, 'user', 'hash', $2::timestamptz, $3, $4)
         RETURNING id",
    )
    .bind(email)
    .bind(created_at)
    .bind(onboarding_completed)
    .bind(display_name)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Given accounts whose emails only differ by case, when the migration runs, then they are
/// merged into the onboarded one, which keeps the workouts and missing profile fields of the
/// other; emails are normalized; and a new case-only duplicate is rejected by the index.
#[sqlx::test(migrations = false)]
async fn migration_merges_case_duplicates(pool: PgPool) {
    apply_migrations(&pool, false).await;

    // Older account, not onboarded, with a display name and a workout.
    let old = insert_raw_user(&pool, "Alice@X.com", "2025-01-01T00:00:00Z", false, Some("Old Alice")).await;
    // Newer account, onboarded, without display name: it is the survivor.
    let survivor = insert_raw_user(&pool, " alice@x.com ", "2025-06-01T00:00:00Z", true, None).await;
    // Unrelated account, only to be normalized.
    let bob = insert_raw_user(&pool, "BOB@x.com", "2025-01-01T00:00:00Z", false, None).await;

    sqlx::query("INSERT INTO workouts (user_id, name) VALUES ($1, 'Old workout')")
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();

    apply_migrations(&pool, true).await;

    let users: Vec<(Uuid, String, Option<String>, bool)> =
        sqlx::query_as("SELECT id, email, display_name, onboarding_completed FROM users ORDER BY email")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        users,
        vec![
            (survivor, "alice@x.com".to_string(), Some("Old Alice".to_string()), true),
            (bob, "bob@x.com".to_string(), None, false),
        ]
    );

    let workout_owner: Uuid = sqlx::query_scalar("SELECT user_id FROM workouts WHERE name = 'Old workout'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(workout_owner, survivor);

    // The unique index on LOWER(email) rejects a case-only duplicate (23505).
    let duplicate = sqlx::query(
        "INSERT INTO users (email, username, password_hash) VALUES ('ALICE@x.com', 'user', 'hash')",
    )
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(duplicate.as_database_error().unwrap().code().as_deref(), Some("23505"));
}
