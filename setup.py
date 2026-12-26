"""Minimal setup script for mimi's Python-side tooling.

mimi is a build system written in Rust.  It is built with Cargo and its
binary is produced at ``target/release/mimi``; see the README for the
supported build commands.

This file does not install a Python package.  It exists only so that
tools which expect a ``setup.py`` (legacy editable installs, some CI
pipelines, and certain development aids) find a valid entry point.  No
modules are declared and no installation is performed.

If Python tooling is added in the future -- for example, a test runner
for the Python projects under ``test/python`` or a documentation build
script -- it may be described here.
"""

from setuptools import setup


if __name__ == "__main__":
    setup(
        name="mimi-tools",
        version="0.1.0",
        description=(
            "Tooling configuration for the mimi build system repository. "
            "Not a Python package; see the README for build instructions."
        ),
        python_requires=">=3.10",
        packages=[],
        install_requires=[],
    )