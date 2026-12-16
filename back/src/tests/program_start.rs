//! Tests of `POST /workouts/program/:index/start`: workout pre-filled from a program day.
//!
//! The program is seeded directly in `cached_programs`: the endpoint reads the
//! cache and never calls the ML engine (its URL points to a closed port).

use axum::http::{header::AUTHORIZATION, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::common::{bearer_for, register_and_login, test_server};
use crate::repositories::program::ProgramRepository;

/// Saves a two-day program in the cache, the way `GET /workouts/program` would.
async fn seed_program(pool: &PgPool, user_id: Uuid) {
    let program = json!({
        "generatedAt": "2020-01-01T00:00:00Z",
        "source": "generated",
        "workouts": [
            {
                "name": "Push day",
                "exercises": [
                    { "exerciseName": "Bench press", "sets": 4, "reps": 8, "weight": 60.0, "weightUnit": "kg" },
                    { "exerciseName": "Dips", "sets": 3, "reps": 12, "weight": null, "weightUnit": "kg" }
                ]
            },
            {
                "name": "Leg day",
                "exercises": [
                    { "exerciseName": "Squat", "sets": 5, "reps": 5, "weight": 225.0, "weightUnit": "lbs" }
                ]
            }
        ]
    });
    ProgramRepository::new(pool.clone()).upsert(user_id, &program, &json!({})).await.unwrap();
}

/// Given a cached program, when the user starts day 0, then the answer is 201 with a
/// workout pre-filled with that day's exercises, in order, and a reference to the program.
#[sqlx::test]
async fn start_creates_prefilled_workout(pool: PgPool) {
    let server = test_server(pool.clone());
    let (user_id, auth) = register_and_login(&server, "start@example.com", "startuser").await;
    seed_program(&pool, user_id).await;

    let response = server.post("/workouts/program/0/start").add_header(AUTHORIZATION, auth).await;

    response.assert_status(StatusCode::CREATED);
    let body: Value = response.json();
    assert_eq!(body["userId"], user_id.to_string());
    assert_eq!(body["name"], "Push day");
    assert_eq!(body["isCompleted"], false);
    assert_eq!(body["programDayIndex"], 0);
    assert!(body["programGeneratedAt"].is_string());

    let exercises = body["exercises"].as_array().unwrap();
    assert_eq!(exercises.len(), 2);
    assert_eq!(exercises[0]["exerciseName"], "Bench press");
    assert_eq!(exercises[0]["sets"], 4);
    assert_eq!(exercises[0]["reps"], 8);
    assert_eq!(exercises[0]["weight"], 60.0);
    assert_eq!(exercises[0]["orderIndex"], 0);
    assert_eq!(exercises[1]["exerciseName"], "Dips");
    assert!(exercises[1]["weight"].is_null());
    assert_eq!(exercises[1]["orderIndex"], 1);
}

/// The reference is the cached program's generation date (the SQL column),
/// and other days of the program can be started too.
#[sqlx::test]
async fn start_keeps_reference_to_program(pool: PgPool) {
    let server = test_server(pool.clone());
    let (user_id, auth) = register_and_login(&server, "ref@example.com", "refuser").await;
    seed_program(&pool, user_id).await;

    let response = server.post("/workouts/program/1/start").add_header(AUTHORIZATION, auth.clone()).await;

    response.assert_status(StatusCode::CREATED);
    let body: Value = response.json();
    assert_eq!(body["name"], "Leg day");
    assert_eq!(body["programDayIndex"], 1);
    assert_eq!(body["exercises"][0]["weightUnit"], "lbs");

    let (generated_at, day_index): (chrono::DateTime<chrono::Utc>, Option<i32>) = sqlx::query_as(
        "SELECT c.generated_at, w.program_day_index
         FROM workouts w JOIN cached_programs c ON c.user_id = w.user_id
         WHERE w.id = $1 AND w.program_generated_at = c.generated_at",
    )
    .bind(body["id"].as_str().unwrap().parse::<Uuid>().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(day_index, Some(1));
    // The date comes from the SQL column (now), not from the JSON (2020).
    assert_ne!(generated_at.format("%Y").to_string(), "2020");

    // The started workout is a regular workout: it is listed with its reference.
    let list = server
        .get(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth)
        .await;
    list.assert_status_ok();
    let workouts: Value = list.json();
    assert_eq!(workouts[0]["programDayIndex"], 1);
}

/// Given a program with 2 days, when the user starts day 2, then the answer is 404
/// and no workout is created.
#[sqlx::test]
async fn out_of_range_index_returns_404(pool: PgPool) {
    let server = test_server(pool.clone());
    let (user_id, auth) = register_and_login(&server, "range@example.com", "rangeuser").await;
    seed_program(&pool, user_id).await;

    let response = server.post("/workouts/program/2/start").add_header(AUTHORIZATION, auth).await;

    response.assert_status(StatusCode::NOT_FOUND);
    assert!(response.json::<Value>()["error"].is_string());
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM workouts WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

/// Given a user without any program, when they start a day, then the answer is 404.
#[sqlx::test]
async fn no_program_returns_404(pool: PgPool) {
    let server = test_server(pool);
    let (_user_id, auth) = register_and_login(&server, "noprog@example.com", "noproguser").await;

    let response = server.post("/workouts/program/0/start").add_header(AUTHORIZATION, auth).await;

    response.assert_status(StatusCode::NOT_FOUND);
}

/// A negative or non-numeric index is rejected with 400 before reaching the service.
#[sqlx::test]
async fn invalid_index_returns_400(pool: PgPool) {
    let server = test_server(pool.clone());
    let (user_id, auth) = register_and_login(&server, "bad@example.com", "baduser").await;
    seed_program(&pool, user_id).await;

    for path in ["/workouts/program/-1/start", "/workouts/program/abc/start"] {
        let response = server.post(path).add_header(AUTHORIZATION, auth.clone()).await;
        response.assert_status(StatusCode::BAD_REQUEST);
    }
}

/// The program used is always the one of the token's user, never another user's.
#[sqlx::test]
async fn uses_only_own_program(pool: PgPool) {
    let server = test_server(pool.clone());
    let (owner_id, _owner_auth) = register_and_login(&server, "owner@example.com", "owneruser").await;
    let (_other_id, other_auth) = register_and_login(&server, "other@example.com", "otheruser").await;
    seed_program(&pool, owner_id).await;

    let response = server.post("/workouts/program/0/start").add_header(AUTHORIZATION, other_auth).await;

    response.assert_status(StatusCode::NOT_FOUND);
}

/// Without a token, the answer is 401.
#[sqlx::test]
async fn missing_token_returns_401(pool: PgPool) {
    let server = test_server(pool.clone());
    let (user_id, _auth) = register_and_login(&server, "anon@example.com", "anonuser").await;
    seed_program(&pool, user_id).await;

    let response = server.post("/workouts/program/0/start").await;

    response.assert_status(StatusCode::UNAUTHORIZED);
    // Sanity check: a token for an unknown user does not create anything either.
    let response = server
        .post("/workouts/program/0/start")
        .add_header(AUTHORIZATION, bearer_for(Uuid::new_v4()))
        .await;
    response.assert_status(StatusCode::NOT_FOUND);
}
