//! Tests of `GET /users/:user_id/stats` on a known dataset built through the API.

use axum::http::{header::AUTHORIZATION, HeaderValue, StatusCode};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::tests::common::{register_and_login, test_server};

/// Creates a workout on `date` with its exercises `(name, sets, reps, weight)`,
/// optionally completed; returns the exercise ids.
async fn workout(
    server: &TestServer,
    auth: &HeaderValue,
    user_id: Uuid,
    date: &str,
    completed: bool,
    exercises: &[(&str, i32, i32, Option<f64>)],
) -> Vec<String> {
    let workout: Value = server
        .post(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": format!("Workout {date}"), "workoutDate": date }))
        .await
        .json();
    let workout_id = workout["id"].as_str().unwrap();

    let mut ids = Vec::new();
    for (name, sets, reps, weight) in exercises {
        let exercise: Value = server
            .post(&format!("/users/{user_id}/workouts/{workout_id}/exercises"))
            .add_header(AUTHORIZATION, auth.clone())
            .json(&json!({ "exerciseName": name, "sets": sets, "reps": reps, "weight": weight }))
            .await
            .json();
        ids.push(exercise["id"].as_str().unwrap().to_string());
    }

    if completed {
        server
            .patch(&format!("/users/{user_id}/workouts/{workout_id}"))
            .add_header(AUTHORIZATION, auth.clone())
            .json(&json!({ "isCompleted": true }))
            .await
            .assert_status_ok();
    }
    ids
}

/// Known dataset (today = Wednesday 2026-12-16):
/// - Wed 12-09, completed: "Développé couché" 5×5 @70
/// - Mon 12-14, completed: "Squat" 3×5 @100, "Bench press" 3×8 @60
/// - Tue 12-15, completed: "squats" with setsData 5@110 and 3@120
/// - Wed 12-16, not completed: "Squat" 1×1 @200 (ignored everywhere)
/// - another user's completed workout (ignored)
async fn seed(server: &TestServer, auth: &HeaderValue, user_id: Uuid) {
    workout(server, auth, user_id, "2026-12-09", true, &[("Développé couché", 5, 5, Some(70.0))]).await;
    workout(
        server,
        auth,
        user_id,
        "2026-12-14",
        true,
        &[("Squat", 3, 5, Some(100.0)), ("Bench press", 3, 8, Some(60.0))],
    )
    .await;
    let ids = workout(server, auth, user_id, "2026-12-15", false, &[("squats", 2, 5, None)]).await;
    server
        .patch(&format!("/users/{user_id}/exercises/{}", ids[0]))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "setsData": [
            { "setNumber": 1, "reps": 5, "weight": 110.0, "isCompleted": true },
            { "setNumber": 2, "reps": 3, "weight": 120.0, "isCompleted": true }
        ]}))
        .await
        .assert_status_ok();
    // Completed after its sets were filled in.
    let listed: Vec<Value> = server
        .get(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .await
        .json();
    let tuesday = listed.iter().find(|w| w["workoutDate"] == "2026-12-15").unwrap();
    server
        .patch(&format!("/users/{user_id}/workouts/{}", tuesday["id"].as_str().unwrap()))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "isCompleted": true }))
        .await
        .assert_status_ok();

    workout(server, auth, user_id, "2026-12-16", false, &[("Squat", 1, 1, Some(200.0))]).await;
}

/// Given the known dataset, when the stats are read, then every figure matches.
#[sqlx::test]
async fn stats_on_known_dataset(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let (bob_id, bob_auth) = register_and_login(&server, "b@example.com", "bobby").await;
    seed(&server, &auth, user_id).await;
    workout(&server, &bob_auth, bob_id, "2026-12-16", true, &[("Squat", 1, 1, Some(300.0))]).await;

    let response = server
        .get(&format!("/users/{user_id}/stats"))
        .add_query_param("today", "2026-12-16")
        .add_query_param("weeks", 2)
        .add_header(AUTHORIZATION, auth)
        .await;

    response.assert_status_ok();
    let stats: Value = response.json();
    assert_eq!(stats["today"], "2026-12-16");
    assert_eq!(stats["workoutCount"], 3);
    // Nothing completed on the 16th yet: the 15th and the 14th.
    assert_eq!(stats["streakDays"], 2);
    assert_eq!(
        stats["weeklyVolume"],
        json!([
            // 5×5×70
            { "weekStart": "2026-12-07", "volumeKg": 1750.0, "workoutCount": 1 },
            // 3×5×100 + 3×8×60 + (5×110 + 3×120)
            { "weekStart": "2026-12-14", "volumeKg": 3850.0, "workoutCount": 2 }
        ])
    );

    let records = stats["personalRecords"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    // "Développé couché" and "Bench press" are the same catalog exercise (bench_press).
    assert_eq!(records[0]["exerciseName"], "Développé couché");
    assert!(records[0]["catalogId"].is_string());
    assert_eq!(records[0]["maxWeightKg"], 70.0);
    assert_eq!(records[0]["reps"], 5);
    assert_eq!(records[0]["achievedOn"], "2026-12-09");
    // "Squat" and "squats" too (squat); the 120 kg set of setsData is the record,
    // the uncompleted 200 kg and Bob's 300 kg are ignored.
    assert_eq!(records[1]["exerciseName"], "Squat");
    assert_eq!(records[1]["maxWeightKg"], 120.0);
    assert_eq!(records[1]["reps"], 3);
    assert_eq!(records[1]["achievedOn"], "2026-12-15");
}

/// A new user gets zeros and the requested number of empty weeks (12 by default).
#[sqlx::test]
async fn stats_of_new_user_are_empty(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let stats: Value = server
        .get(&format!("/users/{user_id}/stats"))
        .add_header(AUTHORIZATION, auth)
        .await
        .json();

    assert_eq!(stats["workoutCount"], 0);
    assert_eq!(stats["streakDays"], 0);
    assert_eq!(stats["weeklyVolume"].as_array().unwrap().len(), 12);
    assert!(stats["personalRecords"].as_array().unwrap().is_empty());
}

/// Another user's stats are forbidden (403), without a token 401, bad `weeks` 422.
#[sqlx::test]
async fn stats_access_and_validation(pool: PgPool) {
    let server = test_server(pool);
    let (alice, alice_auth) = register_and_login(&server, "a@example.com", "alice").await;
    let (_bob, bob_auth) = register_and_login(&server, "b@example.com", "bobby").await;
    let path = format!("/users/{alice}/stats");

    server.get(&path).add_header(AUTHORIZATION, bob_auth).await.assert_status(StatusCode::FORBIDDEN);
    server.get(&path).await.assert_status(StatusCode::UNAUTHORIZED);
    for weeks in [0, 105] {
        server
            .get(&path)
            .add_query_param("weeks", weeks)
            .add_header(AUTHORIZATION, alice_auth.clone())
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
}
