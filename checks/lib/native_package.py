"""Release-tool adapter to the package contract owned by the Rust CLI.

The caller supplies an executable built from its trusted source snapshot, or the
executable of a downloaded release package after the package's build provenance
attestation is verified. Never resolve a validator through PATH or execute any
other downloaded package to validate it.
"""

import json
from pathlib import Path

from release_lib.common import command


class PackageValidator:
    def __init__(self, executable: Path):
        self.executable = executable.resolve(strict=True)

    def _json(self, *arguments):
        result = command(
            [self.executable, "self", "package", *arguments, "--json"],
            cwd=self.executable.parent,
            timeout=120,
            failure="native package validation failed",
        )
        return json.loads(result.stdout)

    def contract(self):
        return self._json("contract")

    def validate_tree(self, root, expected_version=None):
        return self._validate("--directory", root, expected_version)

    def validate_archive(self, archive, expected_version=None):
        return self._validate("--archive", archive, expected_version)

    def _validate(self, kind, path, version):
        arguments = ["validate", kind, str(Path(path).absolute())]
        if version is not None:
            arguments.extend(["--version", version])
        return self._json(*arguments)
