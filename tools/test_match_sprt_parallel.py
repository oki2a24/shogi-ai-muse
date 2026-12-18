"""tools/match_sprt_parallel.py のユニットテスト。

実行: python3 -m unittest discover -s tools -p 'test_*.py'

並列ランナーの核は、対局自体の並列化ではなく「判定の確定を
逐次 SPRT と同一に保つこと」である。割り当ての決定性、
局番号順の確定、境界超過分の破棄、上限到達、再開位置を
偽ワーカーで固定する。
"""

import os
import sys
import threading
import time
import unittest

sys.path.insert(0, os.path.dirname(__file__))

import match_sprt_parallel as par
import sprt as sprt_module


def make_coordinator(max_games=6000, lookahead=32, workers=4,
                     num_openings=1024, elo0=0.0, elo1=15.0,
                     restored=()):
    """テスト用に既定条件の調整役を作る。"""
    return par.Coordinator(
        elo0=elo0, elo1=elo1, alpha=0.05, beta=0.05,
        max_games=max_games, lookahead=lookahead, workers=workers,
        num_openings=num_openings, restored=list(restored))


class TestAssignment(unittest.TestCase):
    """序盤ペアのワーカー割り当て。"""

    def test_pair_assignment_is_deterministic(self):
        # why: 割り当てが実行タイミングで変わると、探索状態の
        # 持ち越しパターンが再現不能になり判定の前提が崩れる
        first = [par.worker_for_pair(p, 1024, 4) for p in range(3000)]
        second = [par.worker_for_pair(p, 1024, 4) for p in range(3000)]
        self.assertEqual(first, second)

    def test_same_opening_reappears_on_different_worker(self):
        # why: 同じ序盤の再登場を毎回未見の探索状態で指すことが
        # 周回ずらし方式の目的。再登場が同じワーカーに戻ると
        # 序盤プール拡大の効果が消える
        for opening in (0, 1, 100, 1023):
            workers = [par.worker_for_pair(opening + cycle * 1024,
                                           1024, 4)
                       for cycle in range(3)]
            self.assertEqual(len(set(workers)), 3)

    def test_assignment_is_balanced(self):
        # why: 担当が偏ると一部のワーカーだけが律速になり、
        # 並列化の時短効果が出ない
        counts = [0, 0, 0, 0]
        for pair in range(3000):
            counts[par.worker_for_pair(pair, 1024, 4)] += 1
        self.assertTrue(all(abs(c - 750) <= 1 for c in counts))

    def test_single_worker_gets_every_pair(self):
        # why: ワーカー1台でも同じコード経路で動くこと
        # （逐次実行との比較や縮退運転のため）
        got = [par.worker_for_pair(p, 1024, 1) for p in range(10)]
        self.assertEqual(got, [0] * 10)


class TestCoordinatorCommit(unittest.TestCase):
    """結果の確定順序と SPRT との同一性。"""

    def test_out_of_order_results_commit_in_game_order(self):
        # why: 並列ワーカーの完了順は不定だが、LLR へ加える
        # 順序は局番号順でなければならない。順序が変わると
        # 停止規則が逐次 SPRT と一致しなくなる
        coord = make_coordinator()
        self.assertEqual(coord.submit(2, "W"), [])
        self.assertEqual(coord.submit(3, "L"), [])
        committed = coord.submit(0, "W")
        self.assertEqual([c["game"] for c in committed], [1])
        committed = coord.submit(1, "D")
        self.assertEqual([c["game"] for c in committed], [2, 3, 4])
        self.assertEqual(coord.next_index, 4)

    def test_llr_matches_sequential_sprt(self):
        # why: 確定後の LLR と勝敗数が、同じ結果列を逐次に
        # 投入した SPRT と完全に一致することが判定同一性の核
        results = ["W", "L", "W", "D", "W", "W", "L", "W"]
        coord = make_coordinator()
        for index in reversed(range(len(results))):
            coord.submit(index, results[index])
        sequential = sprt_module.Sprt(0.0, 15.0, 0.05, 0.05)
        for result in results:
            sequential.add_result(result)
        self.assertEqual(coord.sprt.llr(), sequential.llr())
        self.assertEqual(
            (coord.sprt.wins, coord.sprt.draws, coord.sprt.losses),
            (sequential.wins, sequential.draws, sequential.losses))

    def test_results_after_boundary_are_discarded(self):
        # why: 境界到達局より後の結果を数えると「まとめて判定」
        # 方式に変わり誤採用率が設計より膨らむ。指し終わって
        # いても破棄しなければならない
        # elo1=400 では勝ち1局の LLR 増分が約0.6で、5勝で境界到達
        coord = make_coordinator(elo1=400.0)
        for index in range(5, 10):
            coord.submit(index, "L")
        committed = []
        for index in range(5):
            committed.extend(coord.submit(index, "W"))
        self.assertEqual([c["game"] for c in committed],
                         [1, 2, 3, 4, 5])
        self.assertTrue(coord.done)
        self.assertEqual(coord.sprt.status(), "H1")
        self.assertEqual(coord.sprt.games, 5)
        # 終了後の提出は無視される（実行中だったワーカー分）
        self.assertEqual(coord.submit(10, "W"), [])
        self.assertEqual(coord.sprt.games, 5)

    def test_max_games_caps_commit(self):
        # why: 上限局数を超えて確定すると、事前宣言した判定条件
        # （上限6,000局）と異なる判定になる
        coord = make_coordinator(max_games=4)
        committed = []
        for index in range(6):
            committed.extend(coord.submit(index, "D"))
        self.assertEqual(len(committed), 4)
        self.assertTrue(coord.done)
        self.assertIsNone(coord.sprt.status())

    def test_duplicate_submission_is_rejected(self):
        # why: 同じ局の二重提出は割り当ての不具合であり、
        # 黙って数えると証拠が二重計上されるため明示的に失敗する
        coord = make_coordinator()
        coord.submit(2, "W")
        with self.assertRaises(ValueError):
            coord.submit(2, "L")
        coord.submit(0, "W")
        with self.assertRaises(ValueError):
            coord.submit(0, "W")


class TestDispatch(unittest.TestCase):
    """ペア割り当ての発行条件。"""

    def test_lookahead_limits_dispatch(self):
        # why: 確定済み先頭から先行幅を超えて指すと、境界到達時に
        # 破棄する局が増え、無駄と前提のずれが大きくなる
        coord = make_coordinator(lookahead=4)
        # ペア0はワーカー0、ペア1はワーカー1の担当
        self.assertEqual(coord.claim_pair(0), (0, [0, 1]))
        self.assertEqual(coord.claim_pair(1), (1, [2, 3]))
        # ペア2の先頭局4は先行幅（確定0＋4）の外
        self.assertIsNone(coord.claim_pair(2))
        coord.submit(0, "W")
        coord.submit(1, "W")
        self.assertEqual(coord.claim_pair(2), (2, [4, 5]))

    def test_pair_only_claimed_by_assigned_worker(self):
        # why: 担当外のワーカーが指すと、探索状態の持ち越し
        # パターンが設計と変わり、再登場相関の対策が崩れる
        coord = make_coordinator()
        # ワーカー1には自分の担当ペア1が発行され、ペア0は渡らない
        self.assertEqual(coord.claim_pair(1), (1, [2, 3]))
        self.assertEqual(coord.claim_pair(0), (0, [0, 1]))
        # 同じペアを二重に発行しない（次の担当ペア4が返る）
        self.assertEqual(coord.claim_pair(0), (4, [8, 9]))

    def test_no_dispatch_beyond_max_games(self):
        # why: 上限を超えるペアを割り当てると、確定されない局を
        # 指す無駄が生じ、上限の扱いも曖昧になる
        coord = make_coordinator(max_games=4)
        self.assertEqual(coord.claim_pair(0), (0, [0, 1]))
        self.assertEqual(coord.claim_pair(1), (1, [2, 3]))
        for index in range(4):
            coord.submit(index, "D")
        self.assertIsNone(coord.claim_pair(2))
        self.assertTrue(coord.done)

    def test_odd_max_games_dispatches_partial_pair(self):
        # why: 上限が奇数の場合、最後のペアは1局だけ指す。
        # ペア単位の発行が上限で壊れないこと
        coord = make_coordinator(max_games=5)
        coord.claim_pair(0)
        coord.claim_pair(1)
        for index in range(4):
            coord.submit(index, "D")
        self.assertEqual(coord.claim_pair(2), (2, [4]))


class TestResume(unittest.TestCase):
    """状態ファイルからの再開。"""

    def test_resume_continues_from_committed(self):
        # why: 中断・再起動後に確定済みの続きから割り当てを
        # 再計算できなければ、長時間判定が再開できない
        restored = [
            {"game": 1, "opening": 0, "a_sente": True, "result": "W"},
            {"game": 2, "opening": 0, "a_sente": False, "result": "L"},
            {"game": 3, "opening": 1, "a_sente": True, "result": "W"},
        ]
        coord = make_coordinator(restored=restored)
        self.assertEqual(coord.next_index, 3)
        self.assertEqual((coord.sprt.wins, coord.sprt.losses), (2, 1))
        # ペア1の残り1局（局番号3）は担当ワーカー1へ発行される
        self.assertEqual(coord.claim_pair(1), (1, [3]))

    def test_resume_rejects_inconsistent_state(self):
        # why: 状態ファイルの局番号・序盤・先後が割り当てと
        # 食い違う場合、別条件の記録を混ぜている可能性があり、
        # 黙って続けると判定が無効になるため失敗させる
        restored = [
            {"game": 1, "opening": 5, "a_sente": True, "result": "W"},
        ]
        with self.assertRaises(ValueError):
            make_coordinator(restored=restored)


class TestRunParallelWithFakeWorkers(unittest.TestCase):
    """偽ワーカーでの実行全体。"""

    def test_fake_workers_commit_in_order_and_discard(self):
        # why: 完了順が逆転しても確定は局番号順であり、境界
        # 到達後の結果は破棄されることを、実行経路全体で固定する
        coord = make_coordinator(elo1=400.0, max_games=100,
                                 lookahead=16)
        committed = []
        lock = threading.Lock()

        def on_commit(entry, detail):
            with lock:
                committed.append(entry["game"])

        def factory(worker_id):
            def play(pair_index, game_indices):
                # 後のペアほど早く終わるよう遅延を逆転させる
                time.sleep(max(0.0, 0.02 - pair_index * 0.002))
                return [(index, "W", 50, "A", [])
                        for index in game_indices]
            return play

        par.run_parallel(coord, factory, 4, on_commit)
        # elo1=400 では5勝で H1 到達。それ以降は破棄される
        self.assertEqual(committed, [1, 2, 3, 4, 5])
        self.assertEqual(coord.sprt.status(), "H1")

    def test_fake_workers_respect_assignment(self):
        # why: 各ペアを担当ワーカーだけが指すことが、探索状態の
        # 持ち越し設計（周回ずらし）を守る条件である
        coord = make_coordinator(max_games=40, lookahead=16)
        seen = []
        lock = threading.Lock()

        def factory(worker_id):
            def play(pair_index, game_indices):
                with lock:
                    seen.append((pair_index, worker_id))
                return [(index, "D", 50, "draw", [])
                        for index in game_indices]
            return play

        par.run_parallel(coord, factory, 4, lambda entry, detail: None)
        self.assertEqual(coord.sprt.games, 40)
        for pair_index, worker_id in seen:
            self.assertEqual(
                worker_id, par.worker_for_pair(pair_index, 1024, 4))

    def test_commit_callback_order_is_game_order(self):
        # why: 確定記録を状態ファイルへ書く順序が局番号順でないと、
        # 再開時の検証（局番号の連続性）が壊れ、判定記録が無効になる。
        # 確定処理が競合しても書き込み順序を保たなければならない
        coord = make_coordinator(max_games=40, lookahead=16)
        committed = []
        lock = threading.Lock()

        def on_commit(entry, detail):
            if entry["game"] == 1:
                time.sleep(0.05)  # 先頭の書き込みを遅らせる
            with lock:
                committed.append(entry["game"])

        def factory(worker_id):
            def play(pair_index, game_indices):
                return [(index, "D", 50, "draw", [])
                        for index in game_indices]
            return play

        par.run_parallel(coord, factory, 4, on_commit)
        self.assertEqual(committed, list(range(1, 41)))

    def test_worker_error_propagates_without_hanging(self):
        # why: ワーカーが例外で落ちた場合、担当ペアが未提出のまま
        # 他ワーカーが待ち続けると判定が無言で止まる。例外を
        # 主スレッドへ伝播し、確定済み分から再開できる形で止める
        coord = make_coordinator(max_games=40, lookahead=16)

        def factory(worker_id):
            def play(pair_index, game_indices):
                if worker_id == 0:
                    raise RuntimeError("engine died")
                return [(index, "D", 50, "draw", [])
                        for index in game_indices]
            return play

        with self.assertRaises(RuntimeError):
            par.run_parallel(coord, factory, 4,
                             lambda entry, detail: None)


if __name__ == "__main__":
    unittest.main()
