"""
Request and response of ``POST /api/v1/program/generate``.

This is the contract with the Rust backend (``back/src/services/program.rs``,
``MlProgramRequest`` / ``MlProgramResponse``); change both sides together.
Fields are snake_case. Unknown request fields are ignored, so the backend can
send a new field before this service uses it.
"""

from typing import List, Literal, Optional

from pydantic import BaseModel, ConfigDict, Field


class ProgramRequest(BaseModel):
    """The profile of the user. Health data: never log it."""

    model_config = ConfigDict(extra="ignore")

    fitness_level: Literal["beginner", "intermediate", "advanced"]
    fitness_goals: Optional[str] = Field(None, description="Free text goals of the profile")
    height_cm: Optional[int] = Field(None, ge=1, le=299)
    weight_kg: Optional[float] = Field(None, gt=0, lt=700, description="Used to suggest weights")
    injured_zones: Optional[List[str]] = Field(
        None, description="Labels of the app ('Épaules', 'Genoux'...); exercises loading them are avoided"
    )
    activity_frequency: Optional[Literal["sedentary", "light", "moderate", "active", "very_active"]] = Field(
        None, description="Sets the number of sessions per week"
    )
    training_focus: Optional[List[str]] = Field(
        None, description="Labels of the app ('Force', 'Perte de poids', 'Dos'...): goal and focused muscles"
    )


class ProgramExercise(BaseModel):
    exercise_name: str
    sets: int = Field(..., ge=1)
    reps: int = Field(..., ge=1)
    weight: Optional[float] = Field(None, description="Suggested load; null for bodyweight or unknown body weight")
    weight_unit: Literal["kg", "lbs"] = "kg"


class ProgramWorkout(BaseModel):
    name: str
    exercises: List[ProgramExercise]


class ProgramResponse(BaseModel):
    """One week of workouts. The backend adds ``generatedAt`` and ``source`` itself."""

    workouts: List[ProgramWorkout]
