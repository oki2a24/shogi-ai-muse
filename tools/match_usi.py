"""USIエンジン同士の対局マッチ。局面管理と合法手判定はPython版で行う。

使い方:
    python3 tools/match_usi.py "<エンジンAのコマンド>" "<エンジンBのコマンド>" \
        [局数] [1手のミリ秒] [Aの表示名] [Bの表示名] [--info-log <パス>]

序盤4手はランダムに指して多様性を確保し、先後は局ごとに入れ替える。
同一局面4回で引き分け、256手で打ち切って引き分けとする。

エンジンが USI の info 行を出す場合、各手の最終 info（深さ・
ノード数・評価値・読み筋）を記録し、末尾にエンジンごとの平均を
表示する。--info-log を指定すると、手ごとの記録を JSONL で
書き出す。
"""

import json
import random
import shlex
import subprocess
import sys
import os

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from shogi_ai.board import Board, STARTPOS_SFEN, move_to_usi

MAX_PLY = 256


def parse_info(line):
    """USI の info 行を辞書にする。読めない項目は None のままにする。"""
    info = {"depth": None, "nodes": None, "time": None,
            "score_cp": None, "score_mate": None, "pv": None}
    tokens = line.split()
    i = 1
    while i < len(tokens):
        key = tokens[i]
        if key in ("depth", "nodes", "time") and i + 1 < len(tokens):
            try:
                info[key] = int(tokens[i + 1])
            except ValueError:
                pass
            i += 2
        elif key == "score" and i + 2 < len(tokens):
            try:
                value = int(tokens[i + 2])
            except ValueError:
                value = None
            if tokens[i + 1] == "cp":
                info["score_cp"] = value
            elif tokens[i + 1] == "mate":
                info["score_mate"] = value
            i += 3
        elif key == "pv":
            info["pv"] = " ".join(tokens[i + 1:])
            break
        else:
            i += 1
    return info


class Engine:
    """USIエンジンとの通信を担う簡易クライアント。"""

    def __init__(self, cmd):
        self.proc = subprocess.Popen(
            shlex.split(cmd), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, cwd=os.path.join(os.path.dirname(__file__), ".."),
        )

    def send(self, line):
        """コマンドを1行送る。"""
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def bestmove(self, moves_usi, movetime, start_sfen=None):
        """現在の棋譜に対する最善手をエンジンに聞く。

        movetime が "n<数値>" の形式なら固定ノード数で指させる
        （マシンの負荷に左右されない比較用）。
        start_sfen を渡すと、その局面を開始局面として送る。
        返り値は (最善手, 最終 info の辞書または None)。
        """
        if start_sfen is not None:
            position = f"position sfen {start_sfen}"
        else:
            position = "position startpos"
        if moves_usi:
            position += " moves " + " ".join(moves_usi)
        self.send(position)
        if isinstance(movetime, str) and movetime.startswith("n"):
            self.send(f"go nodes {movetime[1:]}")
        else:
            self.send(f"go movetime {movetime}")
        last_info = None
        while True:
            line = self.proc.stdout.readline().strip()
            if line.startswith("info "):
                last_info = parse_info(line)
            elif line.startswith("bestmove"):
                return line.split()[1], last_info

    def close(self):
        """エンジンを終了する。"""
        self.send("quit")
        self.proc.wait(timeout=10)


def play_game(engine_a, engine_b, a_is_sente, seed, movetime,
              records, game_no, name_a, name_b, start_sfen=None):
    """1局指し、(勝者, 手数) を返す。勝者は 'A' / 'B' / 'draw'。

    エンジンの手ごとの記録は records へ追加する。
    start_sfen を渡すとその局面から開始し、序盤のランダムな
    手は指さない（局面集からの対局用）。
    """
    board = Board.from_sfen(
        start_sfen if start_sfen is not None else STARTPOS_SFEN)
    rng = random.Random(seed)
    moves_usi = []
    seen = {board.hash: 1}
    for ply in range(MAX_PLY):
        legal = board.legal_moves()
        if not legal:
            winner_is_sente = board.turn != 1  # 手番側に手がなく負け
            return ("A" if winner_is_sente == a_is_sente else "B"), ply
        if start_sfen is None and ply < 4:
            move = rng.choice(legal)
        else:
            sente_turn = board.turn == 1
            engine = engine_a if sente_turn == a_is_sente else engine_b
            usi, info = engine.bestmove(moves_usi, movetime,
                                        start_sfen=start_sfen)
            records.append({
                "game": game_no,
                "ply": ply,
                "engine": name_a if engine is engine_a else name_b,
                "move": usi,
                "info": info,
            })
            if usi == "resign":
                return ("B" if sente_turn == a_is_sente else "A"), ply
            if usi == "win":
                # 入玉宣言勝ち。宣言条件はエンジン側で確認済みのため、
                # 宣言した側の勝ちとして記録する。
                return ("A" if sente_turn == a_is_sente else "B"), ply
            move = board.parse_usi_move(usi)
            assert move in legal, f"illegal move {usi} at ply {ply}"
        board.make_move(move)
        moves_usi.append(move_to_usi(move))
        seen[board.hash] = seen.get(board.hash, 0) + 1
        if seen[board.hash] >= 4:
            return "draw", ply + 1
    return "draw", MAX_PLY


def print_info_summary(records, name):
    """エンジンごとの info 集計を1行で表示する。"""
    mine = [r for r in records if r["engine"] == name]
    with_info = [r["info"] for r in mine if r["info"] is not None]
    depths = [i["depth"] for i in with_info if i["depth"] is not None]
    nodes = [i["nodes"] for i in with_info if i["nodes"] is not None]
    avg_depth = f"{sum(depths) / len(depths):.1f}" if depths else "-"
    avg_nodes = f"{sum(nodes) / len(nodes):.0f}" if nodes else "-"
    print(f"INFO {name} avg_depth={avg_depth} avg_nodes={avg_nodes} "
          f"info_moves={len(with_info)}/{len(mine)}")


def main():
    """マッチを行い、結果を表示する。"""
    argv = sys.argv[1:]
    info_log = None
    if "--info-log" in argv:
        idx = argv.index("--info-log")
        info_log = argv[idx + 1]
        argv = argv[:idx] + argv[idx + 2:]
    cmd_a, cmd_b = argv[0], argv[1]
    games = int(argv[2]) if len(argv) > 2 else 10
    movetime = argv[3] if len(argv) > 3 else 300
    if isinstance(movetime, str) and not movetime.startswith("n"):
        movetime = int(movetime)
    name_a = argv[4] if len(argv) > 4 else "A"
    name_b = argv[5] if len(argv) > 5 else "B"
    engine_a = Engine(cmd_a)
    engine_b = Engine(cmd_b)
    records = []
    try:
        tally = {"A": 0, "B": 0, "draw": 0}
        for g in range(games):
            a_is_sente = g % 2 == 0
            winner, plies = play_game(
                engine_a, engine_b, a_is_sente, seed=3000 + g,
                movetime=movetime, records=records, game_no=g + 1,
                name_a=name_a, name_b=name_b,
            )
            tally[winner] += 1
            side = "先手" if a_is_sente else "後手"
            print(f"game {g + 1}: {name_a}({side}) winner={winner} "
                  f"plies={plies}", flush=True)
        print(f"RESULT {name_a} {tally['A']} - {tally['B']} {name_b}, "
              f"draws {tally['draw']}")
        print_info_summary(records, name_a)
        print_info_summary(records, name_b)
        if info_log:
            with open(info_log, "w", encoding="utf-8") as f:
                for record in records:
                    f.write(json.dumps(record, ensure_ascii=False) + "\n")
    finally:
        engine_a.close()
        engine_b.close()


if __name__ == "__main__":
    main()
