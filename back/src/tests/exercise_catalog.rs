//! Exercise catalog: `GET /exercises`, the `catalogId` of workout exercises, and the
//! migration `0014_create_exercise_catalog` that attaches the existing names.

use axum::http::{header::AUTHORIZATION, HeaderValue, StatusCode};
use axum_test::TestServer;
use serde_json::{json, Value};
use sqlx::{Executor, PgPool};
use uuid::Uuid;

use crate::tests::common::{register_and_login, test_server};

/// Version of the catalog migration.
const CATALOG_MIGRATION: i64 = 14;

/// Returns the catalog id of a slug.
async fn catalog_id(pool: &PgPool, slug: &str) -> String {
    let id: Uuid = sqlx::query_scalar("SELECT id FROM exercise_catalog WHERE slug = $1")
        .bind(slug)
        .fetch_one(pool)
        .await
        .unwrap();
    id.to_string()
}

/// Creates a user and a workout; returns `(server, auth, exercises path, user_id)`.
async fn setup(pool: PgPool) -> (TestServer, HeaderValue, String, Uuid) {
    let server = test_server(pool);
    let (user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;
    let workout: Value = server
        .post(&format!("/users/{user_id}/workouts"))
        .add_header(AUTHORIZATION, auth.clone())
        .json(&json!({ "name": "Push day" }))
        .await
        .json();
    let path = format!("/users/{user_id}/workouts/{}/exercises", workout["id"].as_str().unwrap());
    (server, auth, path, user_id)
}

/// Adds an exercise and returns its JSON body.
async fn add_exercise(server: &TestServer, auth: &HeaderValue, path: &str, body: Value) -> Value {
    let response = server.post(path).add_header(AUTHORIZATION, auth.clone()).json(&body).await;
    response.assert_status(StatusCode::CREATED);
    response.json()
}

// ==================== GET /exercises ====================

/// The catalog is returned sorted by name, with the muscle groups of each exercise.
#[sqlx::test]
async fn list_returns_catalog_with_muscle_groups(pool: PgPool) {
    let server = test_server(pool);
    let (_user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let response = server.get("/exercises").add_header(AUTHORIZATION, auth).await;

    response.assert_status_ok();
    let catalog: Vec<Value> = response.json();
    assert_eq!(catalog.len(), 20);
    let bench = catalog.iter().find(|e| e["slug"] == "bench_press").expect("bench_press in catalog");
    assert_eq!(bench["name"], "Développé couché");
    assert_eq!(bench["primaryMuscleGroups"], json!(["chest"]));
    assert_eq!(bench["secondaryMuscleGroups"], json!(["triceps", "shoulders"]));
    assert!(bench["id"].is_string());
}

/// `muscle_group` keeps the exercises working it as a primary or secondary group;
/// an unknown group is a 422.
#[sqlx::test]
async fn list_filters_on_muscle_group(pool: PgPool) {
    let server = test_server(pool);
    let (_user_id, auth) = register_and_login(&server, "a@example.com", "alice").await;

    let hamstrings: Vec<Value> = server
        .get("/exercises")
        .add_query_param("muscle_group", "hamstrings")
        .add_header(AUTHORIZATION, auth.clone())
        .await
        .json();
    let slugs: Vec<&str> = hamstrings.iter().map(|e| e["slug"].as_str().unwrap()).collect();
    assert!(slugs.contains(&"deadlift"), "primary: {slugs:?}");
    assert!(slugs.contains(&"squat"), "secondary: {slugs:?}");
    assert!(!slugs.contains(&"bench_press"));

    let unknown = server
        .get("/exercises")
        .add_query_param("muscle_group", "wings")
        .add_header(AUTHORIZATION, auth)
        .await;
    unknown.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
}

/// Without a token, the catalog answers 401.
#[sqlx::test]
async fn list_without_token_is_401(pool: PgPool) {
    let server = test_server(pool);

    server.get("/exercises").await.assert_status(StatusCode::UNAUTHORIZED);
}

// ==================== Workout exercises reference the catalog ====================

/// A free-text name is matched to the catalog whatever its case, spaces, language
/// (alias) or slug; a name that matches nothing keeps `catalogId: null`.
#[sqlx::test]
async fn exercise_name_is_matched_to_catalog(pool: PgPool) {
    let (server, auth, path, _user_id) = setup(pool.clone()).await;
    let squat = catalog_id(&pool, "squat").await;
    let bench = catalog_id(&pool, "bench_press").await;

    for (name, expected) in [
        ("  SQUAT ", Some(&squat)),
        ("squats", Some(&squat)),
        ("Développé couché", Some(&bench)),
        ("Bench press", Some(&bench)),
        ("bench_press", Some(&bench)),
        ("Mon exercice perso", None),
    ] {
        let exercise = add_exercise(&server, &auth, &path, json!({ "exerciseName": name, "sets": 3, "reps": 10 })).await;
        match expected {
            Some(id) => assert_eq!(exercise["catalogId"], id.as_str(), "{name}"),
            None => assert!(exercise["catalogId"].is_null(), "{name}"),
        }
        // The typed name is kept as is.
        assert_eq!(exercise["exerciseName"], name);
    }
}

/// An explicit `catalogId` wins over the name; an unknown one is a 422.
#[sqlx::test]
async fn explicit_catalog_id_is_used_and_checked(pool: PgPool) {
    let (server, auth, path, _user_id) = setup(pool.clone()).await;
    let squat = catalog_id(&pool, "squat").await;

    let exercise = add_exercise(
        &server,
        &auth,
        &path,
        json!({ "exerciseName": "Squat lourd du lundi", "catalogId": squat, "sets": 5, "reps": 5 }),
    )
    .await;
    assert_eq!(exercise["catalogId"], squat.as_str());

    let unknown = server
        .post(&path)
        .add_header(AUTHORIZATION, auth)
        .json(&json!({ "exerciseName": "Squat", "catalogId": Uuid::new_v4(), "sets": 5, "reps": 5 }))
        .await;
    unknown.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
}

/// Renaming an exercise matches it again; `catalogId` sets the link directly; an
/// update touching neither keeps the link.
#[sqlx::test]
async fn update_keeps_or_changes_catalog_link(pool: PgPool) {
    let (server, auth, path, user_id) = setup(pool.clone()).await;
    let deadlift = catalog_id(&pool, "deadlift").await;
    let plank = catalog_id(&pool, "plank").await;
    let exercise = add_exercise(&server, &auth, &path, json!({ "exerciseName": "Squat", "sets": 3, "reps": 10 })).await;
    let exercise_path = format!("/users/{user_id}/exercises/{}", exercise["id"].as_str().unwrap());
    let patch = |body: Value| {
        let server = &server;
        let auth = auth.clone();
        let exercise_path = exercise_path.clone();
        async move {
            let response = server.patch(&exercise_path).add_header(AUTHORIZATION, auth).json(&body).await;
            response.assert_status_ok();
            response.json::<Value>()
        }
    };

    assert_eq!(patch(json!({ "reps": 8 })).await["catalogId"], exercise["catalogId"]);
    assert_eq!(patch(json!({ "exerciseName": "Deadlift" })).await["catalogId"], deadlift.as_str());
    assert!(patch(json!({ "exerciseName": "Truc perso" })).await["catalogId"].is_null());
    assert_eq!(patch(json!({ "catalogId": plank })).await["catalogId"], plank.as_str());
}

// ==================== Migration ====================

/// Applies the migrations before the catalog one, or only the catalog one.
async fn apply_migrations(pool: &PgPool, only_catalog: bool) {
    for migration in sqlx::migrate!("./migrations").iter() {
        let selected = if only_catalog {
            migration.version == CATALOG_MIGRATION
        } else {
            migration.version < CATALOG_MIGRATION
        };
        if selected {
            pool.execute(&*migration.sql).await.unwrap();
        }
    }
}

/// Given existing exercises with free-text names, when the migration runs, then the
/// known names are attached to the catalog and the others stay unattached, without
/// being added to the (shared) catalog.
#[sqlx::test(migrations = false)]
async fn migration_attaches_existing_names(pool: PgPool) {
    apply_migrations(&pool, false).await;
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (email, username, password_hash) VALUES ('a@example.com', 'alice', 'hash') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let workout_id: Uuid = sqlx::query_scalar("INSERT INTO workouts (user_id, name) VALUES ($1, 'Old') RETURNING id")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    for name in ["SQUAT", " pull-ups ", "Ma variante secrète"] {
        sqlx::query("INSERT INTO exercises (workout_id, exercise_name) VALUES ($1, $2)")
            .bind(workout_id)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    }

    apply_migrations(&pool, true).await;

    let mut links: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT e.exercise_name, c.slug
         FROM exercises e LEFT JOIN exercise_catalog c ON c.id = e.catalog_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    // Sorted here: SQL text order depends on the database collation.
    links.sort();
    assert_eq!(
        links,
        vec![
            (" pull-ups ".to_string(), Some("pull_up".to_string())),
            ("Ma variante secrète".to_string(), None),
            ("SQUAT".to_string(), Some("squat".to_string())),
        ]
    );

    let leaked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exercise_catalog WHERE name ILIKE '%secrète%'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(leaked, 0);
}
