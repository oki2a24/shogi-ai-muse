"""ペア序盤＋SPRT 採用判定の並列ランナー（Mac 4並列用）。

使い方:
    python3 tools/match_sprt_parallel.py "<エンジンAのコマンド>" \
        "<エンジンBのコマンド>" [Aの表示名] [Bの表示名] \
        --state <状態ファイル.jsonl> --preset small-primary \
        [--workers 4] [--lookahead 32] [--info-log <パス>]

判定の確定規則は逐次版 tools/match_sprt.py と同一に保つ。
対局だけを並列化し、結果を LLR へ加える順序は局番号順に
固定する。境界に到達した局より後の結果は、指し終わって
いても破棄する。これにより採用・棄却の停止規則と誤採用率の
設計値は逐次 SPRT と一致する。

割り当ては決定的である。序盤ペア（同一序盤の先後入替2局）を
単位とし、担当ワーカーは（序盤番号＋周回数）mod ワーカー数
で決める。同じ序盤の再登場は毎回別のワーカー（その序盤を
見ていない探索状態）で指されるため、探索状態の持ち越しに
よる結果相関を避けられる。各ワーカーは自分の担当ペアを
番号順に指すので、持ち越しパターンは実行タイミングに
よらず再現する。

状態ファイルは逐次版と同形式（1局1行の JSONL）で、確定した
局だけを局番号順に追記する。中断時は確定済みの続きから
割り当てを再計算し、未確定の先行分は捨てて指し直す。
"""

import argparse
import json
import os
import sys
import threading

sys.path.insert(0, os.path.dirname(__file__))

import match_sprt
import match_usi
import sprt as sprt_module


def worker_for_pair(pair_index, num_openings, workers):
    """ペア番号から担当ワーカー番号を決定的に決める。

    序盤番号に周回数（序盤プールを何周目か）を足して剰余を
    取ることで、同じ序盤の再登場が毎回別のワーカーになる。
    """
    opening = pair_index % num_openings
    cycle = pair_index // num_openings
    return (opening + cycle) % workers


class Coordinator:
    """並列対局の割り当て発行と、局番号順の結果確定を担う。

    スレッド安全である。ワーカーは claim_pair で担当ペアを
    受け取り、submit で結果を提出する。確定した局は submit の
    返り値として局番号順に返る。
    """

    def __init__(self, elo0, elo1, alpha, beta, max_games,
                 lookahead, workers, num_openings, restored=()):
        """判定条件と、状態ファイルから復元した確定済み記録で初期化する。

        restored の各記録は局番号・序盤・先後が割り当てと
        一致しなければならない。食い違えば ValueError
        （別条件の記録を混ぜて判定を無効にしないため）。
        """
        if workers < 1:
            raise ValueError("workers は1以上でなければならない")
        if lookahead < 2:
            raise ValueError("lookahead は2以上でなければならない")
        self.max_games = max_games
        self.lookahead = lookahead
        self.workers = workers
        self.num_openings = num_openings
        self.sprt = sprt_module.Sprt(elo0, elo1, alpha, beta)
        self._lock = threading.Lock()
        self._buffer = {}        # 局番号 -> 結果（未確定）
        self._claimed_pairs = set()
        self._next_index = 0     # 次に確定する局番号（0始まり）
        for position, entry in enumerate(restored):
            opening, a_sente = match_sprt.game_assignment(
                position, num_openings)
            if (entry["game"] != position + 1
                    or entry["opening"] != opening
                    or entry["a_sente"] != a_sente):
                raise ValueError(
                    f"状態ファイルの記録が割り当てと一致しません: "
                    f"{entry!r}（期待: game={position + 1} "
                    f"opening={opening} a_sente={a_sente}）")
            self.sprt.add_result(entry["result"])
            self._next_index += 1
        # 復元時点で既に境界到達・上限到達なら完了扱い
        self._done = (self.sprt.status() is not None
                      or self._next_index >= max_games)

    @property
    def next_index(self):
        """次に確定する局番号（0始まり）＝確定済み局数。"""
        with self._lock:
            return self._next_index

    @property
    def done(self):
        """判定が確定済み（境界到達または上限到達）かどうか。"""
        with self._lock:
            return self._done

    def abort(self):
        """ワーカー例外時に全体を止める。確定済み分は残る。"""
        with self._lock:
            self._done = True
            self._buffer.clear()

    def claim_pair(self, worker_id):
        """このワーカー担当の次のペアを発行する。なければ None。

        返り値は (ペア番号, 指すべき局番号の列)。再開でペアの
        片方だけ確定済みの場合は残りの局だけを返す。発行条件は
        ペア先頭局が「確定済み局数＋先行幅」の内側にあること。
        """
        with self._lock:
            if self._done:
                return None
            pair = self._next_index // 2
            while pair * 2 < self.max_games:
                first = pair * 2
                if first >= self._next_index + self.lookahead:
                    return None
                if (pair not in self._claimed_pairs
                        and worker_for_pair(pair, self.num_openings,
                                            self.workers) == worker_id):
                    games = [g for g in (first, first + 1)
                             if g >= self._next_index
                             and g < self.max_games
                             and g not in self._buffer]
                    if games:
                        self._claimed_pairs.add(pair)
                        return pair, games
                pair += 1
            return None

    def submit(self, game_index, result):
        """1局の結果を提出し、新たに確定した記録の列を返す。

        確定は局番号順に行い、境界到達または上限到達で止める。
        それより後の提出は無視する（実行中だったワーカー分）。
        同じ局の二重提出は割り当ての不具合として ValueError。
        """
        with self._lock:
            if self._done:
                return []
            if game_index < self._next_index or game_index in self._buffer:
                raise ValueError(f"局 {game_index + 1} の二重提出")
            self._buffer[game_index] = result
            committed = []
            while (self._next_index < self.max_games
                   and self._next_index in self._buffer):
                index = self._next_index
                outcome = self._buffer.pop(index)
                self.sprt.add_result(outcome)
                opening, a_sente = match_sprt.game_assignment(
                    index, self.num_openings)
                committed.append({
                    "game": index + 1, "opening": opening,
                    "a_sente": a_sente, "result": outcome,
                })
                self._next_index += 1
                if self.sprt.status() is not None:
                    break
            if (self.sprt.status() is not None
                    or self._next_index >= self.max_games):
                self._done = True
                self._buffer.clear()
            return committed


def run_parallel(coord, worker_factory, num_workers, on_commit):
    """ワーカー群で対局を進め、確定した局を on_commit へ渡す。

    worker_factory(worker_id) は、(ペア番号, 局番号の列) を
    受けて [(局番号, 結果, 手数, 勝者表記, 記録列), ...] を
    返す関数を返す。on_commit は確定記録と対局詳細を受け取る
    関数で、局番号順に呼ばれる。ワーカーの例外は伝播する。
    """
    detail_buffer = {}
    # 提出と確定コールバックを直列化し、状態ファイルへの
    # 書き込み順序を局番号順に保つ。対局自体は並列のまま
    commit_lock = threading.Lock()
    errors = []

    def worker(worker_id):
        play = worker_factory(worker_id)
        try:
            while not coord.done:
                claimed = coord.claim_pair(worker_id)
                if claimed is None:
                    # 担当ペアが先行幅の外にあるか、他ワーカーの
                    # 確定待ち。少し待って再試行する
                    if coord.done:
                        break
                    threading.Event().wait(0.05)
                    continue
                pair_index, game_indices = claimed
                for index, result, plies, winner, records in play(
                        pair_index, game_indices):
                    with commit_lock:
                        detail_buffer[index] = (plies, winner, records)
                        for entry in coord.submit(index, result):
                            detail = detail_buffer.pop(
                                entry["game"] - 1, (None, None, []))
                            on_commit(entry, detail)
        except BaseException as exc:  # ワーカー例外を主スレッドへ
            errors.append(exc)
            coord.abort()

    threads = [threading.Thread(target=worker, args=(i,),
                                 name=f"sprt-worker-{i}")
               for i in range(num_workers)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    if errors:
        raise errors[0]


def main():
    """並列 SPRT 判定対局を実行し、結論を表示する。"""
    parser = argparse.ArgumentParser()
    parser.add_argument("cmd_a")
    parser.add_argument("cmd_b")
    parser.add_argument("name_a", nargs="?", default="A")
    parser.add_argument("name_b", nargs="?", default="B")
    parser.add_argument(
        "--preset", choices=sorted(match_sprt.PRESETS), default=None,
        help="ADR-0017 の判定区分（条件一式）。個別フラグが優先")
    parser.add_argument("--movetime", default=None,
                        help="1手のミリ秒、または固定ノード数 'n<数値>'")
    parser.add_argument("--elo0", type=float, default=None)
    parser.add_argument("--elo1", type=float, default=None)
    parser.add_argument("--alpha", type=float, default=0.05)
    parser.add_argument("--beta", type=float, default=0.05)
    parser.add_argument("--max-games", type=int, default=None)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--lookahead", type=int, default=32,
                        help="確定済み先頭からの先行幅（局数）")
    parser.add_argument(
        "--openings",
        default=os.path.join(os.path.dirname(__file__),
                             "sprt_openings.txt"))
    parser.add_argument("--state", required=True)
    parser.add_argument("--info-log", default=None)
    args = parser.parse_args()

    params = match_sprt.resolve_params(
        args.preset, args.movetime, args.elo0, args.elo1,
        args.max_games)
    movetime = params["movetime"]
    if not movetime.startswith("n"):
        movetime = int(movetime)

    openings = match_sprt.load_openings(args.openings)
    if not openings:
        raise SystemExit(f"局面集が空です: {args.openings}")
    lines = match_sprt.read_state(args.state)
    coord = Coordinator(
        elo0=params["elo0"], elo1=params["elo1"],
        alpha=args.alpha, beta=args.beta,
        max_games=params["max_games"], lookahead=args.lookahead,
        workers=args.workers, num_openings=len(openings),
        restored=lines)
    if lines:
        print(f"resume: {len(lines)} games restored, "
              f"llr={coord.sprt.llr():.3f}", flush=True)
    print(f"SPRT preset={args.preset} movetime={params['movetime']} "
          f"elo0={params['elo0']} elo1={params['elo1']} "
          f"alpha={args.alpha} beta={args.beta} "
          f"bounds=({coord.sprt.lower:.3f}, {coord.sprt.upper:.3f}) "
          f"max_games={params['max_games']} "
          f"workers={args.workers} lookahead={args.lookahead} "
          f"openings={len(openings)} parallel=1", flush=True)

    state_file = open(args.state, "a", encoding="utf-8")
    info_file = (open(args.info_log, "a", encoding="utf-8")
                 if args.info_log else None)
    commit_lock = threading.Lock()
    # 確定時点の勝敗数を局番号順に再現するための累計
    tally = {"W": 0, "D": 0, "L": 0}
    for entry in lines:
        tally[entry["result"]] += 1
    llr_sprt = sprt_module.Sprt(params["elo0"], params["elo1"],
                                args.alpha, args.beta)
    for entry in lines:
        llr_sprt.add_result(entry["result"])

    def on_commit(entry, detail):
        """確定した1局を状態ファイルとログへ局番号順に書く。"""
        plies, winner, records = detail
        with commit_lock:
            tally[entry["result"]] += 1
            llr_sprt.add_result(entry["result"])
            state_file.write(json.dumps(entry) + "\n")
            state_file.flush()
            os.fsync(state_file.fileno())
            if info_file:
                for record in records:
                    info_file.write(
                        json.dumps(record, ensure_ascii=False) + "\n")
                info_file.flush()
            side = "先手" if entry["a_sente"] else "後手"
            print(f"game {entry['game']}: {args.name_a}({side}) "
                  f"opening={entry['opening']} winner={winner} "
                  f"plies={plies} llr={llr_sprt.llr():.3f} "
                  f"W{tally['W']}-D{tally['D']}-L{tally['L']}",
                  flush=True)

    engines = []

    def worker_factory(worker_id):
        """ワーカー専用のエンジンペアを作り、ペア対局関数を返す。"""
        engine_a = match_usi.Engine(args.cmd_a)
        engine_b = match_usi.Engine(args.cmd_b)
        engines.append((engine_a, engine_b))

        def play(pair_index, game_indices):
            results = []
            for index in game_indices:
                opening_idx, a_is_sente = match_sprt.game_assignment(
                    index, len(openings))
                records = []
                winner, plies = match_usi.play_game(
                    engine_a, engine_b, a_is_sente, seed=0,
                    movetime=movetime, records=records,
                    game_no=index + 1,
                    name_a=args.name_a, name_b=args.name_b,
                    start_sfen=openings[opening_idx],
                )
                results.append((
                    index, match_sprt.result_from_winner(winner),
                    plies, winner, records))
            return results

        return play

    try:
        run_parallel(coord, worker_factory, args.workers, on_commit)
    finally:
        state_file.close()
        if info_file:
            info_file.close()
        for engine_a, engine_b in engines:
            engine_a.close()
            engine_b.close()

    s = coord.sprt
    status = s.status() or "UNDECIDED"
    print(f"RESULT {args.name_a} {s.wins} - {s.losses} {args.name_b}, "
          f"draws {s.draws}")
    print(f"SPRT status={status} llr={s.llr():.3f} games={s.games}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
