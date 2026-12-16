//! Validation of the workout and exercise updates: DTO bounds through HTTP,
//! `sets_data` schema, and the CHECK constraints of migration 0012.

use axum::http::{header::AUTHORIZATION, HeaderValue, StatusCode};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::tests::common::{register_and_login, test_server};

/// Creates a user, a workout and one exercise (3 x 10 at 60 kg) through HTTP.
/// Returns `(server, auth, user_id, workout_id, exercise_id)`.
async fn setup(pool: PgPool) -> (TestServer, HeaderValue, Uuid, String, String) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let workout: Value = server
        .post(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": "Push day" }))
        .await
        .json();
    let workout_id = workout["id"].as_str().unwrap().to_string();

    let exercise: Value = server
        .post(&format!("/users/{user_id}/workouts/{workout_id}/exercises"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "exerciseName": "Bench press", "sets": 3, "reps": 10, "weight": 60.0 }))
        .await
        .json();
    let exercise_id = exercise["id"].as_str().unwrap().to_string();

    (server, auth, user_id, workout_id, exercise_id)
}

/// Given an exercise, when it is patched with out-of-range values, then each answer is 422
/// and the exercise is unchanged.
#[sqlx::test]
async fn exercise_update_out_of_range_is_422(pool: PgPool) {
    let (server, auth, user_id, workout_id, exercise_id) = setup(pool).await;
    let path = format!("/users/{user_id}/exercises/{exercise_id}");

    for body in [
        json!({ "sets": -5 }),
        json!({ "exerciseName": "" }),
        json!({ "weight": -10.0 }),
        json!({ "reps": 5000 }),
    ] {
        let response = server.patch(&path).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
        response.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }

    let workout: Value = server
        .get(&format!("/users/{user_id}/workouts/{workout_id}"))
        .add_header(AUTHORIZATION, auth)
        .await
        .json();
    let exercise = &workout["exercises"][0];
    assert_eq!(exercise["sets"], 3);
    assert_eq!(exercise["exerciseName"], "Bench press");
    assert_eq!(exercise["weight"], 60.0);
}

/// Given a sets_data with an arbitrary shape, when the exercise is patched, then 422.
#[sqlx::test]
async fn exercise_update_with_arbitrary_sets_data_is_422(pool: PgPool) {
    let (server, auth, user_id, _workout_id, exercise_id) = setup(pool).await;
    let path = format!("/users/{user_id}/exercises/{exercise_id}");

    for sets_data in [
        json!({ "anything": true }),
        json!([{ "setNumber": 1, "reps": 10, "extra": "field" }]),
        json!([{ "setNumber": 1, "reps": -3 }]),
    ] {
        let response = server
            .patch(&path)
            .add_header(AUTHORIZATION, auth.clone())
            .json(&json!({ "setsData": sets_data }))
            .await;
        response.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
}

/// Given a valid sets_data, when the exercise is patched, then it is stored and returned
/// with the same camelCase shape.
#[sqlx::test]
async fn exercise_update_with_valid_sets_data_is_stored(pool: PgPool) {
    let (server, auth, user_id, _workout_id, exercise_id) = setup(pool).await;
    let sets_data = json!([
        { "setNumber": 1, "reps": 10, "weight": 60.0, "isCompleted": true },
        { "setNumber": 2, "reps": 8, "weight": null, "isCompleted": false }
    ]);

    let response = server
        .patch(&format!("/users/{user_id}/exercises/{exercise_id}"))
        .add_header(AUTHORIZATION, auth)
        .json(&json!({ "setsData": sets_data }))
        .await;

    response.assert_status_ok();
    assert_eq!(response.json::<Value>()["setsData"], sets_data);
}

/// Given a workout, when it is patched with an empty name or a duration of 0, then 422.
#[sqlx::test]
async fn workout_update_out_of_range_is_422(pool: PgPool) {
    let (server, auth, user_id, workout_id, _exercise_id) = setup(pool).await;
    let path = format!("/users/{user_id}/workouts/{workout_id}");

    for body in [json!({ "name": "" }), json!({ "durationMinutes": 0 })] {
        let response = server.patch(&path).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
        response.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
}

/// Given the CHECK constraints, when invalid values are written directly in SQL
/// (bypassing the service), then the database rejects them (23514 = check_violation).
#[sqlx::test]
async fn database_rejects_invalid_values(pool: PgPool) {
    let (_server, _auth, _user_id, workout_id, exercise_id) = setup(pool.clone()).await;
    let exercise_id: Uuid = exercise_id.parse().unwrap();
    let workout_id: Uuid = workout_id.parse().unwrap();

    let exercise_updates = [
        "UPDATE exercises SET sets = -5 WHERE id = $1",
        "UPDATE exercises SET reps = 0 WHERE id = $1",
        "UPDATE exercises SET exercise_name = '' WHERE id = $1",
        "UPDATE exercises SET weight = -1 WHERE id = $1",
        "UPDATE exercises SET sets_data = '{\"not\": \"an array\"}'::jsonb WHERE id = $1",
    ];
    for sql in exercise_updates {
        let error = sqlx::query(sql).bind(exercise_id).execute(&pool).await.unwrap_err();
        assert_eq!(error.as_database_error().unwrap().code().as_deref(), Some("23514"), "{sql}");
    }

    for sql in [
        "UPDATE workouts SET name = '' WHERE id = $1",
        "UPDATE workouts SET duration_minutes = 0 WHERE id = $1",
    ] {
        let error = sqlx::query(sql).bind(workout_id).execute(&pool).await.unwrap_err();
        assert_eq!(error.as_database_error().unwrap().code().as_deref(), Some("23514"), "{sql}");
    }
}
