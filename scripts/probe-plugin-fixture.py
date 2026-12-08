"""Compare serial and concurrent fixture builds on the reported PR revision."""

import json
import os
from pathlib import Path
import subprocess


COPY = '    std::fs::copy(&cdylib, &tmp).expect("copy fixture binary");'
DIAGNOSTIC_COPY = """    std::fs::copy(&cdylib, &tmp).unwrap_or_else(|error| {
        let in_deps = cdylib.parent().and_then(Path::file_name)
            .is_some_and(|name| name == "deps");
        panic!(
            "copy fixture binary: {error}; deps={in_deps}; source exists={}; bundle root exists={}",
            cdylib.is_file(), root.is_dir()
        );
    });"""
FIXTURE_LOCK = """    let fixture_target = target.join("fixture");
    std::fs::create_dir_all(&fixture_target).expect("create fixture target");
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(fixture_target.join("build-bundle.lock"))
        .expect("open fixture build lock");
    lock.lock().expect("lock fixture build");"""


def build():
    result = subprocess.run(
        ["cargo", "test", "--locked", "-p", "vv-plugin", "--lib", "--no-run", "--message-format=json"],
        stdout=subprocess.PIPE, text=True, check=True, timeout=600,
    )
    for line in result.stdout.splitlines():
        message = json.loads(line)
        target = message.get("target", {})
        if target.get("name") == "vv_plugin" and message.get("executable"):
            return message["executable"]
    raise RuntimeError("Cargo did not report the vv-plugin test executable")


def probe(binary, test, limit):
    failures = 0
    copy_failures = 0
    for trial in range(1, limit + 1):
        run = subprocess.run(
            [binary, "testing::tests::" + test, "--exact", "--test-threads=1", "--nocapture"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60,
        )
        if run.returncode or "1 passed" not in run.stdout:
            failures += 1
            copy_failures += "copy fixture binary: No such file" in run.stdout
            print(f"{test} attempt {trial} failed:\n{run.stdout}", flush=True)
            if failures == 3:
                break
    print(f"{test}: {trial - failures}/{trial} passed; {copy_failures} file-not-found copies", flush=True)
    return failures, copy_failures


def main():
    print(f"Fixture build jobs: {os.environ['CARGO_BUILD_JOBS']}", flush=True)
    source = Path("crates/vv-plugin/src/testing.rs")
    original = source.read_text(encoding="utf-8")
    assert original.count(COPY) == 1
    diagnostic = original.replace(COPY, DIAGNOSTIC_COPY)
    try:
        source.write_text(diagnostic, encoding="utf-8")
        binary = build()
        serial, _ = probe(binary, "fixture_scans_as_effect", 20)
        concurrent, copies = probe(binary, "concurrent_builds_return_a_loadable_bundle", 100)
        if not copies:
            print("The reported copy failure did not reproduce", flush=True)
            if serial or concurrent:
                raise RuntimeError("Other fixture probe failures occurred")
            return

        marker = "    let target = target_dir();"
        assert diagnostic.count(marker) == 1
        source.write_text(diagnostic.replace(marker, marker + "\n" + FIXTURE_LOCK), encoding="utf-8")
        print("Repeating the concurrent test with a lock held through the bundle copy", flush=True)
        fixed, _ = probe(build(), "concurrent_builds_return_a_loadable_bundle", 100)
        if serial or fixed or concurrent != copies:
            raise RuntimeError("The fixture probe found failures outside the copy race")
    finally:
        source.write_text(original, encoding="utf-8")


if __name__ == "__main__":
    main()
