#!/usr/bin/env python3
"""Install or remove a lowest-graphics Fast Flag preset in a Roblox.app bundle.

usage: roblox-potato.py [--remove] <Roblox.app>

Flags outside the preset are kept. A Roblox update replaces the bundle, so
run this again afterwards.
"""

import argparse
import json
import os
import sys
from pathlib import Path

# Each name is on Roblox's allowlist; the player ignores any that is not:
# https://devforum.roblox.com/t/3966569
PRESET = {
    "FFlagDebugSkyGray": True,
    "DFFlagDebugPauseVoxelizer": True,
    "DFIntDebugFRMQualityLevelOverride": 1,
    "DFFlagTextureQualityOverrideEnabled": True,
    "DFIntTextureQualityOverride": 1,
    "FIntDebugForceMSAASamples": 1,
    "DFIntCSGLevelOfDetailSwitchingDistance": 1,
    "DFIntCSGLevelOfDetailSwitchingDistanceL12": 1,
    "DFIntCSGLevelOfDetailSwitchingDistanceL23": 1,
    "DFIntCSGLevelOfDetailSwitchingDistanceL34": 1,
    "FIntFRMMinGrassDistance": 0,
    "FIntFRMMaxGrassDistance": 0,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--remove", action="store_true", help="delete the preset's flags")
    parser.add_argument("app", type=Path, help="path to Roblox.app")
    args = parser.parse_args()

    executables = args.app / "Contents" / "MacOS"
    if not executables.is_dir():
        sys.exit(f"{args.app}: not an app bundle")

    settings = executables / "ClientSettings" / "ClientAppSettings.json"
    flags = {}
    if settings.exists():
        try:
            flags = json.loads(settings.read_text(encoding="utf-8-sig"))
        except ValueError as error:
            sys.exit(f"{settings}: invalid JSON, left unchanged: {error}")
        if not isinstance(flags, dict):
            sys.exit(f"{settings}: not a JSON object, left unchanged")
    elif args.remove:
        return

    if args.remove:
        flags = {name: value for name, value in flags.items() if name not in PRESET}
    else:
        flags.update(PRESET)

    settings.parent.mkdir(exist_ok=True)
    # Replaced whole, so an interrupted write cannot lose the user's flags.
    partial = settings.with_suffix(".json.tmp")
    partial.write_text(json.dumps(flags, indent=4) + "\n", encoding="utf-8")
    os.replace(partial, settings)
    print(f"{'removed preset from' if args.remove else 'wrote'} {settings}")


if __name__ == "__main__":
    main()
