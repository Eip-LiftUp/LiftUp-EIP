//! Tests of the analysis history: `POST /ai/analyze` stores its result, and
//! `GET /users/:user_id/analyses` returns it, paginated, to its owner only.
//!
//! The AI service is replaced by a tiny axum server started on `127.0.0.1:0`.

use std::time::Duration;

use axum::{
    http::{header::AUTHORIZATION, StatusCode},
    routing::post,
    Json, Router,
};
use axum_test::multipart::{MultipartForm, Part};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::tests::common::{
    build_test_state, build_test_state_with_ai, register_and_login, server_from_state,
};

/// Starts a fake AI service answering `POST /api/v1/video/analyze` with a valid analysis.
async fn spawn_ai_mock() -> String {
    let router = Router::new().route(
        "/api/v1/video/analyze",
        post(|| async {
            Json(json!({
                "analysis_id": "a1",
                "timestamp": "2026-01-01T00:00:00Z",
                "quality_score": 82.5,
                "detected_exercise": "squat",
                "detection_confidence": 0.97,
                "form_scores": {
                    "depth": 80.0, "alignment": 85.0, "stability": 90.0,
                    "tempo": 70.0, "range_of_motion": 88.0
                },
                "feedback": [{
                    "id": "f1", "type": "positive", "category": "depth",
                    "text": "Good depth", "score": 80.0, "severity": 0
                }],
                "metrics": {
                    "video_fps": 30.0, "total_frames": 90, "frames_analyzed": 90,
                    "processing_time_seconds": 1.5, "model_device": "cpu"
                }
            }))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{address}")
}

/// A small multipart form with a `video` field.
fn video_form() -> MultipartForm {
    let part = Part::bytes(vec![0u8; 1024]).file_name("video.mp4").mime_type("video/mp4");
    MultipartForm::new().add_part("video", part)
}

/// Inserts an analysis directly, with a fixed date so the order is deterministic.
async fn seed_analysis(pool: &PgPool, user_id: Uuid, exercise: &str, score: f64, created_at: &str) {
    sqlx::query(
        "INSERT INTO analyses (user_id, exercise, quality_score, result, created_at)
         VALUES ($1, $2, $3, '{}'::jsonb, $4::timestamptz)",
    )
    .bind(user_id)
    .bind(exercise)
    .bind(score)
    .bind(created_at)
    .execute(pool)
    .await
    .unwrap();
}

/// Given a working AI service, when a video is analysed, then the result is stored for the
/// user and exercise, and returned by the history.
#[sqlx::test]
async fn analyze_stores_the_result(pool: PgPool) {
    let url = spawn_ai_mock().await;
    let server = server_from_state(build_test_state_with_ai(pool, url, Duration::from_secs(2)));
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let response = server
        .post("/ai/analyze")
        .add_query_param("exercise_type", "squat")
        .add_header(AUTHORIZATION, auth.clone())
        .multipart(video_form())
        .await;
    response.assert_status_ok();
    assert_eq!(response.json::<Value>()["analysis_id"], "a1");

    let history = server
        .get(&format!("/users/{user_id}/analyses"))
        .add_header(AUTHORIZATION, auth)
        .await;
    history.assert_status_ok();
    let body: Value = history.json();
    assert_eq!(body["total"], 1);
    assert_eq!(body["page"], 1);
    assert_eq!(body["pageSize"], 20);
    let item = &body["items"][0];
    assert_eq!(item["exercise"], "squat");
    assert_eq!(item["requestedExercise"], "squat");
    assert_eq!(item["qualityScore"], 82.5);
    assert_eq!(item["result"]["analysis_id"], "a1");
    assert_eq!(item["result"]["form_scores"]["depth"], 80.0);
}

/// Given an unreachable AI service, when a video is analysed, then nothing is stored.
#[sqlx::test]
async fn failed_analysis_is_not_stored(pool: PgPool) {
    let server = server_from_state(build_test_state(pool.clone()));
    let (_user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let response = server
        .post("/ai/analyze")
        .add_header(AUTHORIZATION, auth)
        .multipart(video_form())
        .await;
    response.assert_status(StatusCode::SERVICE_UNAVAILABLE);

    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM analyses")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

/// Given 3 analyses, when the history is read 2 by 2, then pages are newest first with the
/// right total, and the `exercise` filter keeps only that exercise.
#[sqlx::test]
async fn history_is_paginated_newest_first(pool: PgPool) {
    let server = server_from_state(build_test_state(pool.clone()));
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    seed_analysis(&pool, user_id, "squat", 60.0, "2026-01-01T00:00:00Z").await;
    seed_analysis(&pool, user_id, "bench", 70.0, "2026-01-02T00:00:00Z").await;
    seed_analysis(&pool, user_id, "squat", 80.0, "2026-01-03T00:00:00Z").await;
    let path = format!("/users/{user_id}/analyses");

    let first: Value = server
        .get(&path)
        .add_query_param("pageSize", 2)
        .add_header(AUTHORIZATION, auth.clone())
        .await
        .json();
    assert_eq!(first["total"], 3);
    assert_eq!(first["pageSize"], 2);
    let scores: Vec<f64> = first["items"].as_array().unwrap().iter().map(|i| i["qualityScore"].as_f64().unwrap()).collect();
    assert_eq!(scores, vec![80.0, 70.0]);

    let second: Value = server
        .get(&path)
        .add_query_param("page", 2)
        .add_query_param("pageSize", 2)
        .add_header(AUTHORIZATION, auth.clone())
        .await
        .json();
    assert_eq!(second["page"], 2);
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["qualityScore"], 60.0);

    let squats: Value = server
        .get(&path)
        .add_query_param("exercise", "squat")
        .add_header(AUTHORIZATION, auth)
        .await
        .json();
    assert_eq!(squats["total"], 2);
    assert!(squats["items"].as_array().unwrap().iter().all(|i| i["exercise"] == "squat"));
}

/// Given another user's id in the path, when the history is read, then the answer is 403.
#[sqlx::test]
async fn history_of_another_user_is_forbidden(pool: PgPool) {
    let server = server_from_state(build_test_state(pool.clone()));
    let (owner_id, _owner_auth) = register_and_login(&server, "owner@example.com", "owner").await;
    let (_other_id, other_auth) = register_and_login(&server, "other@example.com", "other").await;
    seed_analysis(&pool, owner_id, "squat", 60.0, "2026-01-01T00:00:00Z").await;

    let response = server
        .get(&format!("/users/{owner_id}/analyses"))
        .add_header(AUTHORIZATION, other_auth)
        .await;

    response.assert_status(StatusCode::FORBIDDEN);
}

/// Without a token, the history answers 401.
#[sqlx::test]
async fn history_without_token_is_unauthorized(pool: PgPool) {
    let server = server_from_state(build_test_state(pool));
    let (user_id, _auth) = register_and_login(&server, "a@example.com", "alice").await;

    let response = server.get(&format!("/users/{user_id}/analyses")).await;

    response.assert_status(StatusCode::UNAUTHORIZED);
}

/// Out-of-range pagination parameters are rejected with 422.
#[sqlx::test]
async fn invalid_pagination_is_rejected(pool: PgPool) {
    let server = server_from_state(build_test_state(pool));
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let path = format!("/users/{user_id}/analyses");

    for (name, value) in [("page", 0), ("pageSize", 0), ("pageSize", 101)] {
        let response = server
            .get(&path)
            .add_query_param(name, value)
            .add_header(AUTHORIZATION, auth.clone())
            .await;
        response.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
}
