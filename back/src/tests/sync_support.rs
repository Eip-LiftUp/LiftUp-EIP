//! Backend support of the offline sync (#92 / #107): client ids and idempotent
//! creations, `updated_at` everywhere, `?updated_since=`, and `409` on an obsolete version.

use axum::http::{header::AUTHORIZATION, HeaderValue, StatusCode};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::tests::common::{register_and_login, test_server};

/// Creates a workout through HTTP and returns its JSON body.
async fn create_workout(server: &TestServer, auth: &HeaderValue, user_id: Uuid, body: Value) -> Value {
    let response = server
        .post(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&body)
        .await;
    response.assert_status(StatusCode::CREATED);
    response.json()
}

/// Lists the workouts of the user, with an optional `updated_since`.
async fn list_workouts(server: &TestServer, auth: &HeaderValue, user_id: Uuid, since: Option<&str>) -> Vec<Value> {
    let mut request = server.get(&format!("/users/{user_id}/workouts")).add_header(AUTHORIZATION, auth.clone());
    if let Some(since) = since {
        request = request.add_query_param("updated_since", since);
    }
    let response = request.await;
    response.assert_status_ok();
    response.json::<Vec<Value>>()
}

fn names(workouts: &[Value]) -> Vec<&str> {
    workouts.iter().map(|w| w["name"].as_str().unwrap()).collect()
}

// ==================== Client ids and idempotency ====================

/// Given a client id, when the same creation is sent twice, then the first answer is 201
/// with that id, the replay is 200 with the same workout, and there is no duplicate.
#[sqlx::test]
async fn replayed_workout_creation_does_not_duplicate(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let id = Uuid::new_v4();
    let body = json!({ "id": id, "name": "Push day" });

    let first = create_workout(&server, &auth, user_id, body.clone()).await;
    assert_eq!(first["id"], id.to_string());

    let replay = server
        .post(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&body)
        .await;
    replay.assert_status_ok();
    assert_eq!(replay.json::<Value>()["id"], id.to_string());

    assert_eq!(list_workouts(&server, &auth, user_id, None).await.len(), 1);
}

/// Given a workout id taken by another user, when it is reused, then 409 (nothing leaks).
#[sqlx::test]
async fn workout_id_of_another_user_is_conflict(pool: PgPool) {
    let server = test_server(pool);
    let (alice, alice_auth) = register_and_login(&server, "a@example.com", "alice").await;
    let (bob, bob_auth) = register_and_login(&server, "b@example.com", "bobby").await;
    let id = Uuid::new_v4();
    create_workout(&server, &alice_auth, alice, json!({ "id": id, "name": "Alice's" })).await;

    let response = server
        .post(&format!("/users/{bob}/workouts"))
        .add_header(AUTHORIZATION, bob_auth)
        .json(&json!({ "id": id, "name": "Bob's" }))
        .await;

    response.assert_status(StatusCode::CONFLICT);
    assert!(!response.text().contains("Alice"));
}

/// Given a client id, when the same exercise creation is sent twice, then no duplicate;
/// the same id in another workout is a conflict.
#[sqlx::test]
async fn replayed_exercise_creation_does_not_duplicate(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;
    let other = create_workout(&server, &auth, user_id, json!({ "name": "Pull day" })).await;
    let id = Uuid::new_v4();
    let body = json!({ "id": id, "exerciseName": "Bench press", "sets": 3, "reps": 10 });
    let path = |w: &Value| format!("/users/{user_id}/workouts/{}/exercises", w["id"].as_str().unwrap());

    let first = server.post(&path(&workout)).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
    first.assert_status(StatusCode::CREATED);
    assert_eq!(first.json::<Value>()["id"], id.to_string());

    let replay = server.post(&path(&workout)).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
    replay.assert_status_ok();
    assert_eq!(replay.json::<Value>()["id"], id.to_string());

    let elsewhere = server.post(&path(&other)).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
    elsewhere.assert_status(StatusCode::CONFLICT);

    let listed = list_workouts(&server, &auth, user_id, None).await;
    let exercise_count: usize = listed.iter().map(|w| w["exercises"].as_array().unwrap().len()).sum();
    assert_eq!(exercise_count, 1);
}

/// Without a client id, creations keep working as before (server-generated id, 201).
#[sqlx::test]
async fn creation_without_client_id_still_works(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let first = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;
    let second = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;

    assert_ne!(first["id"], second["id"]);
}

// ==================== updated_at and ?updated_since= ====================

/// Exercises now have an `updatedAt`, moved forward by every update.
#[sqlx::test]
async fn exercise_updated_at_moves_on_update(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;
    let exercise: Value = server
        .post(&format!("/users/{user_id}/workouts/{}/exercises", workout["id"].as_str().unwrap()))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "exerciseName": "Bench press", "sets": 3, "reps": 10 }))
        .await
        .json();
    assert!(exercise["updatedAt"].is_string());

    let updated: Value = server
        .patch(&format!("/users/{user_id}/exercises/{}", exercise["id"].as_str().unwrap()))
        .add_header(AUTHORIZATION, auth)
        .json(&json!({ "reps": 12 }))
        .await
        .json();

    let before: chrono::DateTime<chrono::Utc> = exercise["updatedAt"].as_str().unwrap().parse().unwrap();
    let after: chrono::DateTime<chrono::Utc> = updated["updatedAt"].as_str().unwrap().parse().unwrap();
    assert!(after > before);
}

/// Given an old workout and a recent one, `?updated_since=` returns only the recent one;
/// adding then deleting an exercise of the old one makes it come back each time.
#[sqlx::test]
async fn updated_since_filters_and_sees_exercise_changes(pool: PgPool) {
    let server = test_server(pool.clone());
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let old = create_workout(&server, &auth, user_id, json!({ "name": "Old" })).await;
    create_workout(&server, &auth, user_id, json!({ "name": "Recent" })).await;
    let old_id: Uuid = old["id"].as_str().unwrap().parse().unwrap();
    let make_old = || async {
        sqlx::query(
            "UPDATE workouts
             SET updated_at = '2025-01-01T00:00:00Z', exercises_changed_at = '2025-01-01T00:00:00Z'
             WHERE id = $1",
        )
            .bind(old_id)
            .execute(&pool)
            .await
            .unwrap();
    };
    make_old().await;
    let since = "2025-06-01T00:00:00Z";

    assert_eq!(names(&list_workouts(&server, &auth, user_id, Some(since)).await), vec!["Recent"]);
    assert_eq!(list_workouts(&server, &auth, user_id, None).await.len(), 2);

    // An exercise added to the old workout brings it back.
    let exercise: Value = server
        .post(&format!("/users/{user_id}/workouts/{old_id}/exercises"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "exerciseName": "Squat", "sets": 5, "reps": 5 }))
        .await
        .json();
    let mut changed = names(&list_workouts(&server, &auth, user_id, Some(since)).await).iter().map(|s| s.to_string()).collect::<Vec<_>>();
    changed.sort();
    assert_eq!(changed, vec!["Old", "Recent"]);

    // So does the deletion of that exercise (the workout comes back without it).
    make_old().await;
    server
        .delete(&format!("/users/{user_id}/exercises/{}", exercise["id"].as_str().unwrap()))
        .add_header(AUTHORIZATION, auth.clone())
        .await
        .assert_status(StatusCode::NO_CONTENT);
    let after_delete = list_workouts(&server, &auth, user_id, Some(since)).await;
    let old_again = after_delete.iter().find(|w| w["name"] == "Old").expect("old workout returned");
    assert!(old_again["exercises"].as_array().unwrap().is_empty());
    // `lastModifiedAt` is the server date to send next time; `updatedAt` stays the workout's own.
    assert!(old_again["lastModifiedAt"].as_str().unwrap() > since);
    assert!(old_again["updatedAt"].as_str().unwrap().starts_with("2025-01-01"));
}

/// A malformed `updated_since` is rejected with 400.
#[sqlx::test]
async fn invalid_updated_since_is_400(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let response = server
        .get(&format!("/users/{user_id}/workouts"))
        .add_query_param("updated_since", "yesterday")
        .add_header(AUTHORIZATION, auth)
        .await;

    response.assert_status(StatusCode::BAD_REQUEST);
}

// ==================== 409 on an obsolete version ====================

/// Given a workout edited from its current version, then 200; editing again from the
/// old version is 409; from the new version, 200 again.
#[sqlx::test]
async fn workout_update_on_obsolete_version_is_409(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;
    let path = format!("/users/{user_id}/workouts/{}", workout["id"].as_str().unwrap());
    let v1 = workout["updatedAt"].clone();

    let first = server
        .patch(&path)
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": "Device A", "baseUpdatedAt": v1 }))
        .await;
    first.assert_status_ok();
    let v2 = first.json::<Value>()["updatedAt"].clone();

    let stale = server
        .patch(&path)
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": "Device B", "baseUpdatedAt": v1 }))
        .await;
    stale.assert_status(StatusCode::CONFLICT);

    let fresh = server
        .patch(&path)
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": "Device B", "baseUpdatedAt": v2 }))
        .await;
    fresh.assert_status_ok();
    assert_eq!(fresh.json::<Value>()["name"], "Device B");

    // Without baseUpdatedAt, the update is unconditional (unchanged behaviour).
    server
        .patch(&path)
        .add_header(AUTHORIZATION, auth)
        .json(&json!({ "notes": "no version" }))
        .await
        .assert_status_ok();
}

/// A change to one of its exercises does not make an edit of the workout obsolete.
#[sqlx::test]
async fn exercise_change_does_not_conflict_with_workout_edit(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;
    let workout_id = workout["id"].as_str().unwrap();

    server
        .post(&format!("/users/{user_id}/workouts/{workout_id}/exercises"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "exerciseName": "Bench press", "sets": 3, "reps": 10 }))
        .await
        .assert_status(StatusCode::CREATED);

    server
        .patch(&format!("/users/{user_id}/workouts/{workout_id}"))
        .add_header(AUTHORIZATION, auth)
        .json(&json!({ "isCompleted": true, "baseUpdatedAt": workout["updatedAt"] }))
        .await
        .assert_status_ok();
}

/// Given an exercise changed by another device, an edit from the old version is 409
/// and leaves the exercise unchanged.
#[sqlx::test]
async fn exercise_update_on_obsolete_version_is_409(pool: PgPool) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout = create_workout(&server, &auth, user_id, json!({ "name": "Push day" })).await;
    let exercise: Value = server
        .post(&format!("/users/{user_id}/workouts/{}/exercises", workout["id"].as_str().unwrap()))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "exerciseName": "Bench press", "sets": 3, "reps": 10 }))
        .await
        .json();
    let path = format!("/users/{user_id}/exercises/{}", exercise["id"].as_str().unwrap());
    let v1 = exercise["updatedAt"].clone();

    server
        .patch(&path)
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "reps": 12, "baseUpdatedAt": v1 }))
        .await
        .assert_status_ok();

    let stale = server
        .patch(&path)
        .add_header(AUTHORIZATION, auth)
        .json(&json!({ "reps": 6, "baseUpdatedAt": v1 }))
        .await;
    stale.assert_status(StatusCode::CONFLICT);
    assert!(stale.json::<Value>()["error"].as_str().unwrap().contains("current updatedAt"));
}
