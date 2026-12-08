"""Verify headless startup, media import and export of an ARM64 package."""

import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def export_sample(app: Path, source: Path, output: Path, stderr) -> None:
    env = os.environ.copy()
    if stderr is not None:
        env["DYLD_PRINT_LIBRARIES"] = "1"
    with subprocess.Popen(
        [app, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=stderr, text=True, env=env,
    ) as process:
        ids = itertools.count(1)

        def request(method, params):
            number = next(ids)
            message = {"jsonrpc": "2.0", "id": number, "method": method, "params": params}
            process.stdin.write(json.dumps(message) + "\n")
            process.stdin.flush()
            for line in process.stdout:
                response = json.loads(line)
                if response.get("id") == number:
                    if "error" in response:
                        raise RuntimeError(response["error"])
                    return response["result"]
            raise RuntimeError(f"Venturi exited without answering {method}")

        def tool(tool_name, **arguments):
            result = request("tools/call", {"name": tool_name, "arguments": arguments})
            message = result["content"][0]["text"]
            if result.get("isError"):
                raise RuntimeError(f"{tool_name}: {message}")
            return json.loads(message)

        try:
            server = request("initialize", {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "package-runtime-check", "version": "1"},
            })["serverInfo"]
            assert server == {"name": "venturi", "version": "0.8.6"}, server
            print("Venturi 0.8.6 answered the headless MCP handshake")
            process.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
            process.stdin.flush()
            media = tool("import_media", paths=[str(source)])["media"][0]
            assert media["resolution"] == [320, 180] and media["audio_streams"] == 1, media
            print("Imported the 320x180 H.264 sample")
            timeline = tool("create_timeline", name="Package export", from_media=media["id"])
            tool("insert_clip", timeline_id=timeline["id"], media_id=media["id"], at=0)
            job = tool("export", timeline_id=timeline["id"], path=str(output), audio=True)
            deadline = time.monotonic() + 90
            while time.monotonic() < deadline:
                status = tool("export_status", job_id=job["job_id"])
                if status["state"] == "done":
                    assert status["current_frame"] == status["total_frames"] == 24, status
                    print("Venturi reported completion of the 24-frame export")
                    break
                if status["state"] != "running":
                    raise RuntimeError(status)
                time.sleep(0.25)
            else:
                raise RuntimeError("Export did not finish within 90 seconds")
        finally:
            process.stdin.close()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        if process.returncode:
            raise RuntimeError(f"Venturi exited with status {process.returncode}")


def main() -> None:
    source = Path("sample.mp4").resolve()
    output = Path("export.mp4").resolve()
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=1",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1",
        "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-shortest", source,
    ], check=True, timeout=30)
    app = Path(sys.argv[1]).resolve()
    trace = os.environ.get("VENTURI_DYLD_TRACE")
    if trace:
        with Path(trace).open("w") as stderr:
            export_sample(app, source, output, stderr)
    else:
        export_sample(app, source, output, None)

    streams = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-count_frames", "-show_streams", "-of", "json", output,
    ], timeout=30))["streams"]
    video = next(stream for stream in streams if stream["codec_type"] == "video")
    audio = next(stream for stream in streams if stream["codec_type"] == "audio")
    assert (video["codec_name"], video["width"], video["height"]) == ("h264", 320, 180), video
    assert audio["codec_name"] == "aac", audio
    subprocess.run([
        "ffmpeg", "-v", "error", "-xerror", "-i", output, "-map", "0:v:0", "-map", "0:a:0",
        "-threads", "1", "-f", "null", "-",
    ], check=True, timeout=30)
    frames = int(video["nb_read_frames"])
    print(f"Decoded H.264 video and AAC audio. FFprobe read {frames} video frames.")
    if frames != 24:
        raise RuntimeError(f"Expected 24 decodable video frames, got {frames}")


if __name__ == "__main__":
    main()
