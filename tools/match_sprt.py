"""ペア序盤＋SPRT による採用判定ドライバ。

使い方:
    python3 tools/match_sprt.py "<エンジンAのコマンド>" "<エンジンBのコマンド>" \
        [Aの表示名] [Bの表示名] --state <状態ファイル.jsonl> \
        [--movetime 300] [--elo0 0] [--elo1 35] \
        [--alpha 0.05] [--beta 0.05] [--max-games 1000] \
        [--openings tools/sprt_openings.txt] [--info-log <パス>]

局面集の各局面を、A 先手・A 後手の2局セット（ペア）で指す。
序盤が同じで先後だけが入れ替わるため、序盤の偏りと先手有利が
相殺され、固定局数の対局より分散が小さくなる。

1局ごとに結果を状態ファイル（JSONL）へ追記し、SPRT の LLR が
境界に達したら早期終了する。状態ファイルが既に存在すれば、
記録済みの結果を読み込んで続きの局から再開する（長時間の
判定が VM 再起動で中断しても、終わった局を失わないため）。
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))

import match_usi
import sprt as sprt_module


def game_assignment(game_index, num_openings):
    """0始まりの局番号から (局面の番号, Aが先手か) を決める。

    連続する2局が同じ局面のペアになり、先手が入れ替わる。
    局面集を使い切ったら先頭に戻る。
    """
    return (game_index // 2) % num_openings, game_index % 2 == 0


def result_from_winner(winner):
    """play_game の勝者表記を A 視点の "W" / "D" / "L" に写す。"""
    return {"A": "W", "B": "L", "draw": "D"}[winner]


def load_openings(path):
    """局面集ファイルを読み、コメント行と空行を除いた SFEN の列を返す。"""
    openings = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#"):
                openings.append(line)
    return openings


def restore(lines, elo0, elo1, alpha, beta):
    """状態ファイルの記録から (Sprt, 次の局番号) を復元する。"""
    s = sprt_module.Sprt(elo0, elo1, alpha, beta)
    for entry in lines:
        s.add_result(entry["result"])
    return s, len(lines)


def read_state(path):
    """状態ファイルがあれば記録の列を、なければ空列を返す。"""
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def main():
    """SPRT 判定対局を実行し、結論を表示する。"""
    parser = argparse.ArgumentParser()
    parser.add_argument("cmd_a")
    parser.add_argument("cmd_b")
    parser.add_argument("name_a", nargs="?", default="A")
    parser.add_argument("name_b", nargs="?", default="B")
    parser.add_argument("--movetime", default="300",
                        help="1手のミリ秒、または固定ノード数 'n<数値>'")
    parser.add_argument("--elo0", type=float, default=0.0)
    parser.add_argument("--elo1", type=float, default=35.0)
    parser.add_argument("--alpha", type=float, default=0.05)
    parser.add_argument("--beta", type=float, default=0.05)
    parser.add_argument("--max-games", type=int, default=1000)
    parser.add_argument(
        "--openings",
        default=os.path.join(os.path.dirname(__file__), "sprt_openings.txt"))
    parser.add_argument("--state", required=True)
    parser.add_argument("--info-log", default=None)
    args = parser.parse_args()

    movetime = args.movetime
    if not movetime.startswith("n"):
        movetime = int(movetime)

    openings = load_openings(args.openings)
    if not openings:
        raise SystemExit(f"局面集が空です: {args.openings}")
    lines = read_state(args.state)
    s, next_index = restore(lines, args.elo0, args.elo1,
                            args.alpha, args.beta)
    if lines:
        print(f"resume: {len(lines)} games restored, "
              f"llr={s.llr():.3f}", flush=True)
    print(f"SPRT elo0={args.elo0} elo1={args.elo1} "
          f"alpha={args.alpha} beta={args.beta} "
          f"bounds=({s.lower:.3f}, {s.upper:.3f}) "
          f"max_games={args.max_games}", flush=True)

    engine_a = match_usi.Engine(args.cmd_a)
    engine_b = match_usi.Engine(args.cmd_b)
    state_file = open(args.state, "a", encoding="utf-8")
    info_file = (open(args.info_log, "a", encoding="utf-8")
                 if args.info_log else None)
    try:
        g = next_index
        while s.status() is None and g < args.max_games:
            opening_idx, a_is_sente = game_assignment(g, len(openings))
            records = []
            winner, plies = match_usi.play_game(
                engine_a, engine_b, a_is_sente, seed=0,
                movetime=movetime, records=records, game_no=g + 1,
                name_a=args.name_a, name_b=args.name_b,
                start_sfen=openings[opening_idx],
            )
            result = result_from_winner(winner)
            s.add_result(result)
            entry = {"game": g + 1, "opening": opening_idx,
                     "a_sente": a_is_sente, "result": result}
            state_file.write(json.dumps(entry) + "\n")
            state_file.flush()
            if info_file:
                for record in records:
                    info_file.write(
                        json.dumps(record, ensure_ascii=False) + "\n")
                info_file.flush()
            side = "先手" if a_is_sente else "後手"
            print(f"game {g + 1}: {args.name_a}({side}) "
                  f"opening={opening_idx} winner={winner} "
                  f"plies={plies} llr={s.llr():.3f} "
                  f"W{s.wins}-D{s.draws}-L{s.losses}", flush=True)
            g += 1
    finally:
        state_file.close()
        if info_file:
            info_file.close()
        engine_a.close()
        engine_b.close()

    status = s.status() or "UNDECIDED"
    print(f"RESULT {args.name_a} {s.wins} - {s.losses} {args.name_b}, "
          f"draws {s.draws}")
    print(f"SPRT status={status} llr={s.llr():.3f} games={s.games}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
