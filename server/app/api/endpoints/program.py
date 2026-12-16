"""
Program generation endpoint, called by the Rust backend for ``GET /workouts/program``.
"""

from dataclasses import asdict

from fastapi import APIRouter

from app.models.program import ProgramRequest, ProgramResponse
from app.services.program_generator import Profile, generate_program

router = APIRouter()


@router.post("/generate", response_model=ProgramResponse)
async def generate(request: ProgramRequest) -> ProgramResponse:
    """
    Generate one week of workouts from the user's profile.

    Rule-based for now (see ``app/services/program_generator.py``): the same
    profile always gives the same program. An invalid body gives ``422``, which
    the backend treats as a failure (it then serves its cached program).
    """
    profile = Profile(
        fitness_level=request.fitness_level,
        fitness_goals=request.fitness_goals,
        height_cm=request.height_cm,
        weight_kg=request.weight_kg,
        injured_zones=tuple(request.injured_zones or ()),
        activity_frequency=request.activity_frequency,
        training_focus=tuple(request.training_focus or ()),
    )
    workouts = generate_program(profile)
    return ProgramResponse.model_validate({"workouts": [asdict(w) for w in workouts]})
