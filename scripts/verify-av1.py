import base64
import json
import os
import subprocess

p = subprocess.Popen(
    ["./squashfs-root/usr/bin/vv-app", "mcp"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
)


def rpc(i, method, params):
    data = {"jsonrpc": "2.0", "method": method, "params": params}
    if i is not None:
        data["id"] = i
    p.stdin.write(json.dumps(data) + "\n")
    p.stdin.flush()
    if i is None:
        return
    row = json.loads(p.stdout.readline())
    assert "result" in row, str(row)[:200]
    return row["result"]


def call(i, name, /, **kwargs):
    res = rpc(i, "tools/call", {"name": name, "arguments": kwargs})
    assert not res.get("isError"), str(res)[:400]
    for x in res["content"]:
        if x["type"] == "image":
            return base64.b64decode(x["data"])

    return json.loads(res["content"][0]["text"])


rpc(
    1,
    "initialize",
    {
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "check", "version": "0"},
    },
)
rpc(None, "notifications/initialized", {})
res = call(
    2, "import_media", paths=[os.path.abspath("aom.mkv"), os.path.abspath("svt.mkv")]
)
assert not res["errors"] and len(res["media"]) == 2, "Both AV1 clips must be imported"
for m in res["media"]:
    assert m["duration_frames"] == 50
    timeline = call(3, "create_timeline", name=m["name"], from_media=m["id"])
    tid = timeline.get("id") or timeline["timeline_id"]
    call(4, "insert_clip", timeline_id=tid, media_id=m["id"], at=0)
    for i in [0, 24, 25, 49, 1]:
        png = call(5 + i, "render_frame", timeline_id=tid, frame=i, max_width=320)
        assert png.startswith(b"\x89PNG")
        rgb = subprocess.check_output(
            [
                "ffmpeg",
                "-v",
                "error",
                "-i",
                "-",
                "-frames:v",
                "1",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "-",
            ],
            input=png,
        )
        assert len(rgb) == 320 * 240 * 3
        center = rgb[3 * (320 * 120 + 160) :][:3]
        print(m["name"], i, list(center), flush=True)
        c = 0 if i < 25 else 2
        assert center[c] > 220 and all(center[k] < 35 for k in range(3) if k != c)
p.stdin.close()
assert p.wait(10) == 0
