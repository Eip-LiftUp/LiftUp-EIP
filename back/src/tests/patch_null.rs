//! PATCH semantics (#100): an absent field keeps its value, `null` clears a nullable
//! field, and `null` on a field that cannot be empty is refused with `422`.

use axum::http::{header::AUTHORIZATION, HeaderValue, StatusCode};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::tests::common::{register_and_login, test_server};

/// Sends a PATCH and returns the response, after checking its status.
async fn patch(server: &TestServer, auth: &HeaderValue, path: &str, body: Value, status: StatusCode) -> Value {
    let response = server.patch(path).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
    response.assert_status(status);
    if status == StatusCode::OK {
        response.json()
    } else {
        Value::Null
    }
}

// ==================== User profile ====================

/// Given a profile with health data, when a PATCH omits these fields, then they are kept.
#[sqlx::test]
async fn user_patch_without_the_fields_keeps_them(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let path = format!("/users/{user_id}");
    let health = json!({
        "medicalNotes": "Asthma",
        "injuredZones": ["knee"],
        "hasInjuries": true,
        "heightCm": 170,
        "weightKg": 60.5,
    });
    patch(&server, &auth, &path, health, StatusCode::OK).await;

    let user = patch(&server, &auth, &path, json!({ "displayName": "Alice" }), StatusCode::OK).await;

    assert_eq!(user["displayName"], "Alice");
    assert_eq!(user["medicalNotes"], "Asthma");
    assert_eq!(user["injuredZones"], json!(["knee"]));
    assert_eq!(user["hasInjuries"], true);
    assert_eq!(user["heightCm"], 170);
    assert_eq!(user["weightKg"], 60.5);
}

/// Given a profile with health data, when a PATCH sends `null` for these fields, then
/// they are cleared, and the fields that were not sent are kept.
#[sqlx::test]
async fn user_patch_with_null_clears_the_fields(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let path = format!("/users/{user_id}");
    let profile = json!({
        "displayName": "Alice",
        "medicalNotes": "Asthma",
        "injuredZones": ["knee"],
        "hasInjuries": true,
        "heightCm": 170,
        "weightKg": 60.5,
        "birthDate": "1995-04-12",
        "fitnessGoals": "Gain strength",
        "activityFrequency": "moderate",
        "trainingFocus": ["strength"],
    });
    patch(&server, &auth, &path, profile, StatusCode::OK).await;

    let cleared = json!({
        "medicalNotes": null,
        "injuredZones": null,
        "hasInjuries": null,
        "heightCm": null,
        "weightKg": null,
        "birthDate": null,
        "fitnessGoals": null,
        "activityFrequency": null,
        "trainingFocus": null,
    });
    let user = patch(&server, &auth, &path, cleared, StatusCode::OK).await;

    for field in [
        "medicalNotes", "injuredZones", "hasInjuries", "heightCm", "weightKg",
        "birthDate", "fitnessGoals", "activityFrequency", "trainingFocus",
    ] {
        assert_eq!(user[field], Value::Null, "{field} not cleared");
    }
    assert_eq!(user["displayName"], "Alice");

    // Read again: the values are really cleared in the database.
    let stored: Value = server.get(&path).add_header(AUTHORIZATION, auth).await.json();
    assert_eq!(stored["medicalNotes"], Value::Null);
    assert_eq!(stored["injuredZones"], Value::Null);
    assert_eq!(stored["displayName"], "Alice");
}

/// Given `null` on a profile field that cannot be empty, when patched, then `422`.
#[sqlx::test]
async fn user_patch_refuses_null_on_not_null_fields(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let path = format!("/users/{user_id}");

    for body in [json!({ "fitnessLevel": null }), json!({ "onboardingCompleted": null })] {
        patch(&server, &auth, &path, body, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
}

// ==================== Workouts and exercises ====================

/// Creates a workout with notes and a duration, and an exercise with a weight, notes,
/// sets data and a catalog link. Returns the server, token, workout path and exercise path.
async fn workout_with_exercise(pool: PgPool) -> (TestServer, HeaderValue, String, String) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout: Value = server
        .post(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": "Push", "durationMinutes": 45, "notes": "Felt good" }))
        .await
        .json();
    let workout_id = workout["id"].as_str().unwrap();
    let exercise: Value = server
        .post(&format!("/users/{user_id}/workouts/{workout_id}/exercises"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "exerciseName": "Bench press", "sets": 3, "reps": 8, "weight": 60.0, "notes": "Slow" }))
        .await
        .json();
    let exercise_id: Uuid = exercise["id"].as_str().unwrap().parse().unwrap();
    assert!(exercise["catalogId"].is_string(), "bench press is in the catalog");

    let exercise_path = format!("/users/{user_id}/exercises/{exercise_id}");
    let sets_data = json!({ "setsData": [{ "setNumber": 1, "reps": 8, "weight": 60.0, "isCompleted": true }] });
    patch(&server, &auth, &exercise_path, sets_data, StatusCode::OK).await;

    (server, auth, format!("/users/{user_id}/workouts/{workout_id}"), exercise_path)
}

/// Given a workout, when a PATCH omits notes and duration, then they are kept; when
/// it sends `null`, then they are cleared.
#[sqlx::test]
async fn workout_patch_distinguishes_absent_and_null(pool: PgPool) {
    let (server, auth, workout_path, _) = workout_with_exercise(pool).await;

    let kept = patch(&server, &auth, &workout_path, json!({ "name": "Push day" }), StatusCode::OK).await;
    assert_eq!(kept["name"], "Push day");
    assert_eq!(kept["notes"], "Felt good");
    assert_eq!(kept["durationMinutes"], 45);

    let cleared =
        patch(&server, &auth, &workout_path, json!({ "notes": null, "durationMinutes": null }), StatusCode::OK).await;
    assert_eq!(cleared["notes"], Value::Null);
    assert_eq!(cleared["durationMinutes"], Value::Null);
    assert_eq!(cleared["name"], "Push day");
}

/// Given `null` on a workout field that cannot be empty, when patched, then `422`.
#[sqlx::test]
async fn workout_patch_refuses_null_on_not_null_fields(pool: PgPool) {
    let (server, auth, workout_path, _) = workout_with_exercise(pool).await;

    for body in [json!({ "name": null }), json!({ "workoutDate": null }), json!({ "isCompleted": null })] {
        patch(&server, &auth, &workout_path, body, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
}

/// Given an exercise, when a PATCH omits its optional fields, then they are kept;
/// when it sends `null`, then the weight, notes, sets data and catalog link are cleared.
#[sqlx::test]
async fn exercise_patch_distinguishes_absent_and_null(pool: PgPool) {
    let (server, auth, _, exercise_path) = workout_with_exercise(pool).await;

    let kept = patch(&server, &auth, &exercise_path, json!({ "sets": 4 }), StatusCode::OK).await;
    assert_eq!(kept["sets"], 4);
    assert_eq!(kept["weight"], 60.0);
    assert_eq!(kept["notes"], "Slow");
    assert_eq!(kept["setsData"].as_array().map(Vec::len), Some(1));
    assert!(kept["catalogId"].is_string());

    let cleared = json!({ "weight": null, "notes": null, "setsData": null, "catalogId": null });
    let exercise = patch(&server, &auth, &exercise_path, cleared, StatusCode::OK).await;
    assert_eq!(exercise["weight"], Value::Null);
    assert_eq!(exercise["notes"], Value::Null);
    assert_eq!(exercise["setsData"], Value::Null);
    assert_eq!(exercise["catalogId"], Value::Null);
    assert_eq!(exercise["sets"], 4);
    assert_eq!(exercise["exerciseName"], "Bench press");
}

/// Given `null` on an exercise field that cannot be empty, when patched, then `422`.
#[sqlx::test]
async fn exercise_patch_refuses_null_on_not_null_fields(pool: PgPool) {
    let (server, auth, _, exercise_path) = workout_with_exercise(pool).await;

    for field in ["exerciseName", "sets", "reps", "weightUnit", "orderIndex", "isCompleted"] {
        let mut body = serde_json::Map::new();
        body.insert(field.to_string(), Value::Null);
        patch(&server, &auth, &exercise_path, Value::Object(body), StatusCode::UNPROCESSABLE_ENTITY).await;
    }
}
