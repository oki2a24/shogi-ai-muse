#!/usr/bin/env python3
"""ラウンド29用に、Mac コーパスから重複のない局面を選別する。

mac-out/selfplay26/ の .jsonl をファイル名順に走査し、SFEN が
初出の局面だけを先頭から SELECT_TARGET 件（既定 500 万）集める。
生成器の分布は全 wave で同一のため、走査の先頭から集めても
分布の偏りは生じない。目標件数に届かなければ異常終了する
（空データで静かに成功する事故の再発防止）。
"""

import glob
import json
import os
import sys


def main():
    target = int(os.environ.get("SELECT_TARGET", "5000000"))
    src_dir = sys.argv[1] if len(sys.argv) > 1 else "mac-out/selfplay26"
    out_path = (
        sys.argv[2] if len(sys.argv) > 2 else "mac-out/round29/selected.jsonl"
    )
    files = sorted(glob.glob(os.path.join(src_dir, "*.jsonl")))
    if not files:
        print(f"ERROR: no .jsonl files in {src_dir}", file=sys.stderr)
        return 1
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    seen = set()
    scanned = 0
    kept = 0
    bad = 0
    files_used = 0
    with open(out_path, "w", encoding="utf-8") as out:
        for path in files:
            if kept >= target:
                break
            files_used += 1
            with open(path, encoding="utf-8") as f:
                for line in f:
                    scanned += 1
                    try:
                        sfen = json.loads(line)["sfen"]
                    except (json.JSONDecodeError, KeyError):
                        bad += 1
                        continue
                    if sfen in seen:
                        continue
                    seen.add(sfen)
                    out.write(line if line.endswith("\n") else line + "\n")
                    kept += 1
                    if kept >= target:
                        break
            print(
                f"{os.path.basename(path)}: scanned {scanned}, kept {kept}",
                flush=True,
            )
    print(
        f"SELECT_DONE: scanned={scanned} kept={kept} bad={bad} "
        f"files_used={files_used}/{len(files)}"
    )
    if kept != target:
        print(
            f"ERROR: kept {kept} != target {target}", file=sys.stderr
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
