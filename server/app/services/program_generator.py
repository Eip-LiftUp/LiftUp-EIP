"""
Rule-based training program generator, behind ``POST /api/v1/program/generate``.

There is no trained model for programs yet: this module builds one week of
workouts from the profile with fixed rules, so the backend gets a valid program
today. The output is deterministic (same profile, same program), which keeps
the backend cache meaningful. A learned model can replace ``generate_program``
later without changing the HTTP contract.

Rules:

- **Sessions per week** come from ``activity_frequency``, capped by the level
  (beginner 3, intermediate 4, advanced 5): 2 or 3 sessions give full body
  workouts, 4 an upper/lower split, 5 push/pull/legs + upper/lower.
- **Goal** (sets, reps, load) comes from ``training_focus`` and ``fitness_goals``
  keywords: strength (5 reps), endurance / weight loss (15 reps), muscle gain
  (10 reps, the default).
- **Injuries:** an exercise that loads an injured zone is replaced by the next
  alternative of its slot, or dropped if none is safe.
- **Focus:** exercises of a muscle group in ``training_focus`` get one more set.
- **Weights** are suggested from the body weight (rounded to 2.5 kg), only when
  it is known; bodyweight exercises have no weight.

Exercise names are those of the backend catalog (``exercise_catalog``), so the
workouts created from the program are linked to it.

This module only uses the standard library: it does not depend on FastAPI or
pydantic, and its input is health data that must never be logged.
"""

from __future__ import annotations

import unicodedata
from dataclasses import dataclass, field
from typing import Dict, FrozenSet, Iterable, List, Optional, Sequence, Tuple

# ---------------------------------------------------------------------------
# Input / output
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Profile:
    """The profile fields the generator uses (see the HTTP contract)."""

    fitness_level: str = "beginner"
    fitness_goals: Optional[str] = None
    height_cm: Optional[int] = None
    weight_kg: Optional[float] = None
    injured_zones: Sequence[str] = ()
    activity_frequency: Optional[str] = None
    training_focus: Sequence[str] = ()


@dataclass(frozen=True)
class PlannedExercise:
    exercise_name: str
    sets: int
    reps: int
    weight: Optional[float]
    weight_unit: str = "kg"


@dataclass(frozen=True)
class PlannedWorkout:
    name: str
    exercises: List[PlannedExercise] = field(default_factory=list)


# ---------------------------------------------------------------------------
# Normalization of the free-text values sent by the app
# ---------------------------------------------------------------------------


def normalize(text: str) -> str:
    """Lowercase, without accents nor surrounding spaces: ``"Épaules "`` -> ``"epaules"``."""
    decomposed = unicodedata.normalize("NFKD", text)
    return "".join(c for c in decomposed if not unicodedata.combining(c)).strip().lower()


# Injury zones: the app sends French labels ("Épaules", "Dos / Lombaires"...);
# English words are accepted too. Matched by substring on the normalized label.
_ZONE_KEYWORDS: Tuple[Tuple[str, str], ...] = (
    ("epaule", "shoulders"),
    ("shoulder", "shoulders"),
    ("coude", "elbows"),
    ("elbow", "elbows"),
    ("poignet", "wrists"),
    ("wrist", "wrists"),
    ("lombaire", "lower_back"),
    ("dos", "lower_back"),
    ("back", "lower_back"),
    ("cervical", "neck"),
    ("nuque", "neck"),
    ("neck", "neck"),
    ("hanche", "hips"),
    ("hip", "hips"),
    ("genou", "knees"),
    ("knee", "knees"),
    ("cheville", "ankles"),
    ("ankle", "ankles"),
)


def injured_joints(zones: Iterable[str]) -> FrozenSet[str]:
    """Maps the injury labels to joints; unknown labels are ignored."""
    joints = set()
    for zone in zones:
        label = normalize(zone)
        joints.update(joint for keyword, joint in _ZONE_KEYWORDS if keyword in label)
    return frozenset(joints)


# Training focus labels of the app, mapped to the muscle groups of the exercises.
_FOCUS_GROUPS: Dict[str, str] = {
    "pectoraux": "chest",
    "dos": "back",
    "jambes": "legs",
    "epaules": "shoulders",
    "bras": "arms",
}

STRENGTH = "strength"
HYPERTROPHY = "hypertrophy"
ENDURANCE = "endurance"

_STRENGTH_WORDS = ("force", "strength", "powerlifting")
_ENDURANCE_WORDS = ("perte de poids", "cardio", "endurance", "seche", "maigrir", "weight loss", "fat loss")
_HYPERTROPHY_WORDS = ("prise de masse", "muscle", "masse", "hypertroph", "volume")


def goal_of(profile: Profile) -> str:
    """Strength if asked; endurance if asked without muscle gain; else hypertrophy."""
    text = " ".join(normalize(t) for t in [*profile.training_focus, profile.fitness_goals or ""])
    if any(word in text for word in _STRENGTH_WORDS):
        return STRENGTH
    if any(word in text for word in _ENDURANCE_WORDS) and not any(w in text for w in _HYPERTROPHY_WORDS):
        return ENDURANCE
    return HYPERTROPHY


# ---------------------------------------------------------------------------
# Exercise library
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class ExerciseSpec:
    name: str
    group: str
    #: Joints loaded by the exercise: skipped if one of them is injured.
    joints: FrozenSet[str]
    #: Working weight for 10 reps of a beginner, as a fraction of the body weight;
    #: ``None`` for a bodyweight exercise.
    ratio: Optional[float]
    compound: bool = True
    #: Lowest level allowed to do it.
    min_level: str = "beginner"


def _ex(name, group, joints, ratio, compound=True, min_level="beginner") -> ExerciseSpec:
    return ExerciseSpec(name, group, frozenset(joints), ratio, compound, min_level)


EXERCISES: Dict[str, ExerciseSpec] = {
    spec.name: spec
    for spec in (
        _ex("Squat", "legs", {"knees", "hips", "lower_back", "ankles"}, 0.5),
        _ex("Presse à cuisses", "legs", {"knees", "hips"}, 1.0),
        _ex("Fentes", "legs", {"knees", "hips", "ankles"}, None),
        _ex("Leg extension", "legs", {"knees"}, 0.3, compound=False),
        _ex("Leg curl", "legs", {"knees"}, 0.25, compound=False),
        _ex("Soulevé de terre roumain", "legs", {"lower_back", "hips"}, 0.5),
        _ex("Soulevé de terre", "legs", {"lower_back", "hips", "knees"}, 0.6, min_level="intermediate"),
        _ex("Mollets debout", "legs", {"ankles"}, 0.4, compound=False),
        _ex("Développé couché", "chest", {"shoulders", "elbows", "wrists"}, 0.4),
        _ex("Développé incliné", "chest", {"shoulders", "elbows", "wrists"}, 0.35),
        _ex("Pompes", "chest", {"shoulders", "elbows", "wrists"}, None),
        _ex("Dips", "chest", {"shoulders", "elbows"}, None, min_level="intermediate"),
        _ex("Développé militaire", "shoulders", {"shoulders", "elbows", "wrists", "lower_back", "neck"}, 0.25),
        _ex("Élévations latérales", "shoulders", {"shoulders"}, 0.05, compound=False),
        _ex("Face pulls", "shoulders", {"elbows"}, 0.1, compound=False),
        _ex("Tractions", "back", {"shoulders", "elbows", "wrists"}, None, min_level="intermediate"),
        _ex("Rowing barre", "back", {"lower_back", "elbows", "wrists"}, 0.35),
        _ex("Rowing haltères", "back", {"elbows", "wrists"}, 0.15),
        _ex("Curl biceps", "arms", {"elbows", "wrists"}, 0.1, compound=False),
    )
}

# A slot is an ordered list of alternatives: the first one that is allowed
# (level, injuries) is used.
_SQUAT = ("Squat", "Presse à cuisses", "Fentes", "Leg extension")
_LEGS = ("Presse à cuisses", "Fentes", "Leg extension")
_HINGE = ("Soulevé de terre roumain", "Leg curl")
_HEAVY_HINGE = ("Soulevé de terre", "Soulevé de terre roumain", "Leg curl")
_HAMSTRINGS = ("Leg curl",)
_CALVES = ("Mollets debout",)
_PUSH = ("Développé couché", "Pompes", "Développé incliné")
_INCLINE = ("Développé incliné", "Pompes")
_DIPS = ("Dips", "Pompes")
_OVERHEAD = ("Développé militaire", "Élévations latérales", "Face pulls")
_LATERAL = ("Élévations latérales", "Face pulls")
_VERTICAL_PULL = ("Tractions", "Rowing haltères", "Face pulls")
_ROW = ("Rowing barre", "Rowing haltères", "Face pulls")
_DB_ROW = ("Rowing haltères", "Face pulls")
_CURL = ("Curl biceps",)
_FACE_PULL = ("Face pulls",)

Template = Tuple[str, Tuple[Tuple[str, ...], ...]]

_FULL_BODY: Tuple[Template, ...] = (
    ("Full body A", (_SQUAT, _PUSH, _ROW, _HINGE, _CURL)),
    ("Full body B", (_LEGS, _OVERHEAD, _VERTICAL_PULL, _INCLINE, _CALVES)),
    ("Full body C", (_SQUAT, _INCLINE, _DB_ROW, _HINGE, _LATERAL)),
)
_UPPER_LOWER: Tuple[Template, ...] = (
    ("Haut du corps A", (_PUSH, _ROW, _OVERHEAD, _VERTICAL_PULL, _CURL)),
    ("Bas du corps A", (_SQUAT, _HINGE, _LEGS, _CALVES)),
    ("Haut du corps B", (_INCLINE, _VERTICAL_PULL, _LATERAL, _DB_ROW, _FACE_PULL)),
    ("Bas du corps B", (_HEAVY_HINGE, _LEGS, _HAMSTRINGS, _CALVES)),
)
_PUSH_PULL_LEGS: Tuple[Template, ...] = (
    ("Poussée", (_PUSH, _OVERHEAD, _INCLINE, _DIPS, _LATERAL)),
    ("Tirage", (_VERTICAL_PULL, _ROW, _DB_ROW, _FACE_PULL, _CURL)),
    ("Jambes", (_SQUAT, _HEAVY_HINGE, _LEGS, _HAMSTRINGS, _CALVES)),
    ("Haut du corps", (_PUSH, _ROW, _OVERHEAD, _VERTICAL_PULL, _CURL)),
    ("Bas du corps", (_LEGS, _HINGE, _HAMSTRINGS, _CALVES)),
)

# ---------------------------------------------------------------------------
# Volume, load and frequency tables
# ---------------------------------------------------------------------------

_LEVELS = ("beginner", "intermediate", "advanced")
_MAX_SESSIONS = {"beginner": 3, "intermediate": 4, "advanced": 5}
_SESSIONS_BY_FREQUENCY = {"sedentary": 2, "light": 3, "moderate": 3, "active": 4, "very_active": 5}
_DEFAULT_SESSIONS = 3

#: (sets, reps of compound exercises, reps of isolation exercises) per goal.
_GOAL_VOLUME = {STRENGTH: (4, 5, 12), HYPERTROPHY: (3, 10, 12), ENDURANCE: (3, 15, 15)}
_LEVEL_LOAD = {"beginner": 1.0, "intermediate": 1.4, "advanced": 1.8}
#: Load factor by reps, relative to 10 reps.
_REPS_LOAD = {5: 1.15, 10: 1.0, 12: 0.92, 15: 0.8}
_PLATE_KG = 2.5


def level_of(profile: Profile) -> str:
    """The fitness level, ``beginner`` if unknown."""
    return profile.fitness_level if profile.fitness_level in _LEVELS else "beginner"


def sessions_per_week(profile: Profile) -> int:
    """Sessions from the activity frequency, capped by the level."""
    wanted = _SESSIONS_BY_FREQUENCY.get(profile.activity_frequency or "", _DEFAULT_SESSIONS)
    return min(wanted, _MAX_SESSIONS[level_of(profile)])


def templates_for(sessions: int) -> Tuple[Template, ...]:
    """The workouts of the week for ``sessions`` sessions."""
    if sessions <= 3:
        return _FULL_BODY[:sessions]
    if sessions == 4:
        return _UPPER_LOWER
    return _PUSH_PULL_LEGS[:sessions]


def suggested_weight(spec: ExerciseSpec, body_weight: Optional[float], level: str, reps: int) -> Optional[float]:
    """Indicative working weight, rounded to 2.5 kg (at least 2.5 kg).

    ``None`` for a bodyweight exercise or when the body weight is unknown.
    """
    if spec.ratio is None or not body_weight or body_weight <= 0:
        return None
    raw = body_weight * spec.ratio * _LEVEL_LOAD[level] * _REPS_LOAD.get(reps, 1.0)
    return max(_PLATE_KG, round(raw / _PLATE_KG) * _PLATE_KG)


def _allowed(spec: ExerciseSpec, level: str, injured: FrozenSet[str]) -> bool:
    return _LEVELS.index(level) >= _LEVELS.index(spec.min_level) and not (spec.joints & injured)


# ---------------------------------------------------------------------------
# Generation
# ---------------------------------------------------------------------------


def generate_program(profile: Profile) -> List[PlannedWorkout]:
    """Builds one week of workouts for ``profile``.

    A slot whose alternatives are all unsafe is dropped, and so is a workout left
    without exercises: with many injured zones the week can be short (or empty).
    """
    level = level_of(profile)
    injured = injured_joints(profile.injured_zones)
    focus = {_FOCUS_GROUPS[k] for k in (normalize(f) for f in profile.training_focus) if k in _FOCUS_GROUPS}
    base_sets, compound_reps, isolation_reps = _GOAL_VOLUME[goal_of(profile)]
    if level == "advanced":
        base_sets += 1

    workouts = []
    for name, slots in templates_for(sessions_per_week(profile)):
        exercises: List[PlannedExercise] = []
        used = set()
        for slot in slots:
            spec = next(
                (EXERCISES[n] for n in slot if n not in used and _allowed(EXERCISES[n], level, injured)),
                None,
            )
            if spec is None:
                continue
            used.add(spec.name)
            reps = compound_reps if spec.compound else isolation_reps
            sets = base_sets + (1 if spec.group in focus else 0)
            exercises.append(
                PlannedExercise(
                    exercise_name=spec.name,
                    sets=sets,
                    reps=reps,
                    weight=suggested_weight(spec, profile.weight_kg, level, reps),
                )
            )
        if exercises:
            workouts.append(PlannedWorkout(name=name, exercises=exercises))
    return workouts
