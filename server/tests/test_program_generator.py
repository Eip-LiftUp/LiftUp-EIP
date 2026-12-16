"""Tests of the rule-based program generator and of POST /api/v1/program/generate."""

import pytest

from app.services.program_generator import (
    EXERCISES,
    ENDURANCE,
    HYPERTROPHY,
    STRENGTH,
    Profile,
    generate_program,
    goal_of,
    injured_joints,
    sessions_per_week,
    suggested_weight,
)

# Names of the backend catalog (migration 0014): the program must only use them.
CATALOG_NAMES = {
    "Squat", "Soulevé de terre", "Soulevé de terre roumain", "Développé couché",
    "Développé incliné", "Développé militaire", "Tractions", "Rowing barre",
    "Rowing haltères", "Dips", "Pompes", "Curl biceps", "Élévations latérales",
    "Face pulls", "Presse à cuisses", "Leg curl", "Leg extension", "Mollets debout",
    "Fentes", "Planche",
}


def names(workouts):
    return [e.exercise_name for w in workouts for e in w.exercises]


def test_new_user_gets_a_valid_program():
    """A new user has only the default level: the program is still complete."""
    workouts = generate_program(Profile())

    assert [w.name for w in workouts] == ["Full body A", "Full body B", "Full body C"]
    for workout in workouts:
        assert workout.exercises
        for exercise in workout.exercises:
            assert exercise.sets >= 1 and exercise.reps >= 1
            assert exercise.weight is None  # body weight unknown
            assert exercise.weight_unit == "kg"


def test_exercise_names_are_catalog_names():
    assert set(EXERCISES) <= CATALOG_NAMES
    for level in ("beginner", "intermediate", "advanced"):
        for frequency in ("sedentary", "moderate", "active", "very_active"):
            profile = Profile(fitness_level=level, activity_frequency=frequency)
            assert set(names(generate_program(profile))) <= CATALOG_NAMES


def test_same_profile_gives_same_program():
    profile = Profile(fitness_level="intermediate", weight_kg=80, injured_zones=("Genoux",))
    assert generate_program(profile) == generate_program(profile)


@pytest.mark.parametrize(
    "level, frequency, expected",
    [
        ("beginner", None, 3),
        ("beginner", "very_active", 3),
        ("beginner", "sedentary", 2),
        ("intermediate", "active", 4),
        ("intermediate", "very_active", 4),
        ("advanced", "very_active", 5),
        ("advanced", "light", 3),
    ],
)
def test_sessions_follow_frequency_capped_by_level(level, frequency, expected):
    profile = Profile(fitness_level=level, activity_frequency=frequency)
    assert sessions_per_week(profile) == expected
    assert len(generate_program(profile)) == expected


def test_split_depends_on_sessions():
    four = generate_program(Profile(fitness_level="intermediate", activity_frequency="active"))
    assert [w.name for w in four] == ["Haut du corps A", "Bas du corps A", "Haut du corps B", "Bas du corps B"]
    five = generate_program(Profile(fitness_level="advanced", activity_frequency="very_active"))
    assert [w.name for w in five][:3] == ["Poussée", "Tirage", "Jambes"]


@pytest.mark.parametrize(
    "focus, goals, expected",
    [
        ((), None, HYPERTROPHY),
        (("Force",), None, STRENGTH),
        (("Perte de poids",), None, ENDURANCE),
        (("Cardio", "Prise de masse"), None, HYPERTROPHY),
        ((), "Je veux gagner en force", STRENGTH),
        ((), "Perdre du poids, faire du cardio", ENDURANCE),
    ],
)
def test_goal_from_focus_and_free_text(focus, goals, expected):
    assert goal_of(Profile(training_focus=focus, fitness_goals=goals)) == expected


def test_goal_sets_reps():
    strength = generate_program(Profile(training_focus=("Force",)))
    squat = next(e for e in strength[0].exercises if e.exercise_name == "Squat")
    assert (squat.sets, squat.reps) == (4, 5)

    endurance = generate_program(Profile(training_focus=("Perte de poids",)))
    squat = next(e for e in endurance[0].exercises if e.exercise_name == "Squat")
    assert (squat.sets, squat.reps) == (3, 15)


def test_injury_labels_of_the_app_are_understood():
    assert injured_joints(["Épaules", "Dos / Lombaires", "Genoux"]) == {"shoulders", "lower_back", "knees"}
    assert injured_joints(["Coudes", "Poignets", "Cervicales", "Hanches", "Chevilles"]) == {
        "elbows", "wrists", "neck", "hips", "ankles",
    }
    assert injured_joints(["knee", "inconnu"]) == {"knees"}


def test_injured_zones_are_avoided():
    workouts = generate_program(Profile(injured_zones=("Genoux",)))
    for name in names(workouts):
        assert "knees" not in EXERCISES[name].joints, name

    workouts = generate_program(Profile(injured_zones=("Épaules",)))
    assert "Développé couché" not in names(workouts)
    for name in names(workouts):
        assert "shoulders" not in EXERCISES[name].joints, name


def test_unsafe_exercise_is_replaced_by_an_alternative():
    """Knee injury: the squat slot falls back to a safe alternative or is dropped,
    and no workout is left empty."""
    healthy = generate_program(Profile())
    injured = generate_program(Profile(injured_zones=("Genoux",)))
    assert "Squat" in names(healthy)
    assert "Squat" not in names(injured)
    assert all(w.exercises for w in injured)


def test_everything_injured_gives_short_but_valid_program():
    zones = ("Épaules", "Coudes", "Poignets", "Dos / Lombaires", "Cervicales", "Hanches", "Genoux", "Chevilles")
    workouts = generate_program(Profile(injured_zones=zones))
    assert all(w.exercises for w in workouts)  # empty workouts are dropped


def test_level_gates_advanced_exercises():
    beginner = names(generate_program(Profile(fitness_level="beginner")))
    assert "Tractions" not in beginner and "Soulevé de terre" not in beginner
    advanced = names(generate_program(Profile(fitness_level="advanced", activity_frequency="very_active")))
    assert "Tractions" in advanced and "Soulevé de terre" in advanced


def test_focus_adds_a_set():
    base = generate_program(Profile())
    focused = generate_program(Profile(training_focus=("Pectoraux",)))
    bench = lambda ws: next(e for e in ws[0].exercises if e.exercise_name == "Développé couché")  # noqa: E731
    assert bench(focused).sets == bench(base).sets + 1


def test_suggested_weight():
    bench = EXERCISES["Développé couché"]
    assert suggested_weight(bench, 80, "beginner", 10) == 32.5  # 80 * 0.4 = 32 -> 32.5
    assert suggested_weight(bench, 80, "advanced", 10) == 57.5  # 32 * 1.8 = 57.6
    assert suggested_weight(bench, None, "beginner", 10) is None
    assert suggested_weight(EXERCISES["Pompes"], 80, "beginner", 10) is None
    assert suggested_weight(EXERCISES["Élévations latérales"], 40, "beginner", 12) == 2.5  # minimum


# ---------------------------------------------------------------------------
# HTTP endpoint (needs FastAPI's TestClient, i.e. httpx)
# ---------------------------------------------------------------------------


@pytest.fixture
def client():
    pytest.importorskip("httpx")
    from fastapi import FastAPI
    from fastapi.testclient import TestClient

    from app.api.endpoints import program

    # Only this router: importing app.main would load the video models (torch, mediapipe).
    app = FastAPI()
    app.include_router(program.router, prefix="/api/v1/program")
    return TestClient(app)


def test_endpoint_returns_the_backend_contract(client):
    """The body the Rust backend sends for a new user gives a valid program."""
    body = {
        "fitness_level": "beginner",
        "fitness_goals": None,
        "height_cm": None,
        "weight_kg": None,
        "injured_zones": None,
        "activity_frequency": None,
        "training_focus": None,
    }
    response = client.post("/api/v1/program/generate", json=body)

    assert response.status_code == 200
    workouts = response.json()["workouts"]
    assert len(workouts) == 3
    exercise = workouts[0]["exercises"][0]
    assert set(exercise) == {"exercise_name", "sets", "reps", "weight", "weight_unit"}
    assert exercise["weight_unit"] == "kg"


def test_endpoint_uses_the_profile(client):
    body = {
        "fitness_level": "intermediate",
        "weight_kg": 80,
        "injured_zones": ["Genoux"],
        "activity_frequency": "active",
        "training_focus": ["Force"],
        "unknown_future_field": 1,
    }
    response = client.post("/api/v1/program/generate", json=body)

    assert response.status_code == 200
    workouts = response.json()["workouts"]
    assert len(workouts) == 4
    all_names = [e["exercise_name"] for w in workouts for e in w["exercises"]]
    assert "Squat" not in all_names
    assert any(e["weight"] for w in workouts for e in w["exercises"])


def test_endpoint_rejects_invalid_level(client):
    response = client.post("/api/v1/program/generate", json={"fitness_level": "expert"})
    assert response.status_code == 422
