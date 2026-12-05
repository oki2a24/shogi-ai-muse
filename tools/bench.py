"""複数エンジンの探索速度を nodes 固定で比較するベンチマーク。

使い方:
    python3 tools/bench.py <ラベル=コマンド> [ラベル=コマンド ...]

中盤局面と終盤寄りの局面で、指定ノード数の探索にかかる時間を測る。
初期局面は定跡手が即座に返るため対象にしない。
"""

import subprocess
import sys
import time

CASES = [
    ("midgame", "position sfen ln1gkgsnl/1r5b1/pp1pppppp/2p3P2/9/2P6/"
                "PP1PPPPPP/1B5R1/LNSGKGSNL w - 1"),
    ("lategame", "position sfen lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/"
                 "PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28"),
]
NODES = 200000


def run(cmd, position_line):
    """エンジンに局面と go nodes を送り、bestmove までの時間を返す。"""
    proc = subprocess.Popen(
        cmd.split(), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    )
    proc.stdin.write(position_line + "\n")
    proc.stdin.flush()
    start = time.monotonic()
    proc.stdin.write(f"go nodes {NODES}\n")
    proc.stdin.flush()
    # info 行が先に出るため、bestmove 行まで読み進める。
    while True:
        line = proc.stdout.readline()
        if line.startswith("bestmove"):
            break
    elapsed = time.monotonic() - start
    proc.stdin.write("quit\n")
    proc.stdin.flush()
    proc.wait(timeout=10)
    return line.strip(), elapsed


def main():
    """引数で指定された全エンジンを計測する。"""
    for spec in sys.argv[1:]:
        name, cmd = spec.split("=", 1)
        for label, pos in CASES:
            move, elapsed = run(cmd, pos)
            nps = NODES / elapsed if elapsed > 0 else 0
            print(f"{name:10s} {label:9s} {move:18s} "
                  f"{elapsed:6.2f}s  ~{nps:,.0f} nps")


if __name__ == "__main__":
    main()
