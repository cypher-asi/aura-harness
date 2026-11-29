"""Queue one Level Sequence in Movie Render Queue and render it in the editor.
UNTESTED HERE: written against the UE 5.4 Python API docs; Unreal wasn't
available to run it. Needs the Movie Render Queue plugin.

    UnrealEditor-Cmd <project>.uproject -ExecutePythonScript="mrq_render.py" -unattended

Edit the three paths below, or set them from the environment (MRQ_MAP,
MRQ_SEQUENCE, MRQ_CONFIG).
"""
import os

import unreal

MAP = os.environ.get("MRQ_MAP", "/Game/Maps/L_Shot")
SEQUENCE = os.environ.get("MRQ_SEQUENCE", "/Game/Cinematics/SEQ_Shot010")
CONFIG = os.environ.get("MRQ_CONFIG", "/Game/Cinematics/MRQ_Final")


def main():
    subsystem = unreal.get_editor_subsystem(unreal.MoviePipelineQueueSubsystem)
    queue = subsystem.get_queue()
    queue.delete_all_jobs()
    job = queue.allocate_new_job(unreal.MoviePipelineExecutorJob)
    job.map = unreal.SoftObjectPath(MAP)
    job.sequence = unreal.SoftObjectPath(SEQUENCE)
    config = unreal.load_asset(CONFIG)
    if config is None:
        unreal.log_error(f"mrq_render: no MRQ config at {CONFIG}")
        return
    job.set_configuration(config)
    unreal.log(f"mrq_render: rendering {SEQUENCE} in {MAP} with {CONFIG}")
    subsystem.render_queue_with_executor(unreal.MoviePipelinePIEExecutor)


main()
