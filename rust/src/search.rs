//! 探索（Rust版）。Python版 search.py と同じアルゴリズム・同じ定数で
//! 実装する: ネガマックス+αβ、PVS、静止探索、置換表、反復深化、
//! キラー手・履歴による手の並び替え、静止探索のデルタプルーニング、
//! 王手局面での探索延長、千日手は2回目の出現を引き分けとして扱う。

use std::time::{Duration, Instant};

use crate::board::{
    move_from_sq, move_is_drop, move_is_promotion, move_to_sq, Board,
};
use crate::evaluate::{evaluate, piece_value};
use crate::nnue::{extract_features, Network};

/// 詰みのスコア。これより絶対値が大きい評価値は詰み筋を表す。
pub const MATE_SCORE: i32 = 1_000_000;
const INF: i32 = 10_000_000;

/// 探索の制限時間・ノード数に達したことを伝える内部エラー。
#[derive(Debug)]
struct Timeout;

/// 置換表のエントリ数。ハッシュの下位ビットで引く固定長表にする。
const TT_SIZE: usize = 1 << 21;
const TT_MASK: u64 = (TT_SIZE - 1) as u64;

#[derive(Clone, Copy)]
struct TTEntry {
    /// 局面ハッシュ全体。衝突の検出に使う（0は空きを表す）。
    hash: u64,
    depth: i32,
    /// 0=exact、1=lower、2=upper。
    flag: u8,
    value: i32,
    best_move: u16,
}

impl TTEntry {
    /// 空きエントリ。
    const EMPTY: TTEntry = TTEntry {
        hash: 0,
        depth: -1,
        flag: 0,
        value: 0,
        best_move: 0,
    };
}

/// 探索に使う評価関数の種別。
pub enum Evaluator {
    /// 手作り評価（evaluate.rs）。
    Handcrafted,
    /// 学習型評価（NNUE）。
    Nnue(Network),
}

/// 探索器。局面を渡して最善手と評価値を得る。
pub struct Searcher {
    tt: Vec<TTEntry>,
    killers: Vec<[u16; 2]>,
    history: Vec<i32>,
    /// 探索したノード数（直近の search_bestmove の分）。
    pub nodes: u64,
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    evaluator: Evaluator,
}

impl Default for Searcher {
    /// 置換表と統計、手の並び替え用の履歴を初期化する。
    fn default() -> Self {
        Searcher {
            tt: vec![TTEntry::EMPTY; TT_SIZE],
            killers: Vec::new(),
            history: vec![0; 65536],
            nodes: 0,
            deadline: None,
            node_limit: None,
            evaluator: Evaluator::Handcrafted,
        }
    }
}

impl Searcher {
    /// 評価関数の種別を差し替える。
    pub fn set_evaluator(&mut self, evaluator: Evaluator) {
        self.evaluator = evaluator;
    }

    /// 局面を先手視点で評価する（設定された評価関数による）。
    fn eval(&self, board: &Board) -> i32 {
        match &self.evaluator {
            Evaluator::Handcrafted => evaluate(board),
            Evaluator::Nnue(net) => net.forward(&extract_features(board)).round() as i32,
        }
    }

    /// 反復深化で最善手を探し、(手, 手番視点の評価値) を返す。
    ///
    /// 合法手がない場合は (None, -MATE_SCORE) を返す。
    /// 時間またはノード数の制限に達した場合は、完了した深さの結果を使う。
    /// 制限で打ち切られた場合も、引数の盤面は元の状態のまま返る。
    pub fn search_bestmove(
        &mut self,
        board: &mut Board,
        max_depth: i32,
        time_limit: Option<f64>,
        node_limit: Option<u64>,
    ) -> (Option<u16>, i32) {
        self.nodes = 0;
        self.killers.clear();
        self.deadline = time_limit
            .map(|sec| Instant::now() + Duration::from_secs_f64(sec));
        self.node_limit = node_limit;
        let legal = board.legal_moves();
        if legal.is_empty() {
            return (None, -MATE_SCORE);
        }
        let mut best_move = Some(legal[0]);
        let mut best_score = -INF;
        for depth in 1..=max_depth {
            match self.search_root(board, depth) {
                Ok((m, score)) => {
                    if m.is_some() {
                        best_move = m;
                        best_score = score;
                    }
                }
                Err(Timeout) => break,
            }
            if best_score.abs() > MATE_SCORE - 1000 {
                break;
            }
        }
        (best_move, best_score)
    }

    /// 制限に達していたら Timeout を返す。
    fn check_limit(&mut self) -> Result<(), Timeout> {
        self.nodes += 1;
        if let Some(limit) = self.node_limit {
            if self.nodes >= limit {
                return Err(Timeout);
            }
        }
        if let Some(deadline) = self.deadline {
            if self.nodes % 1024 == 0 && Instant::now() >= deadline {
                return Err(Timeout);
            }
        }
        Ok(())
    }

    /// ルート局面について深さ depth の探索を行い、最善手と評価値を返す。
    fn search_root(
        &mut self,
        board: &mut Board,
        depth: i32,
    ) -> Result<(Option<u16>, i32), Timeout> {
        let mut alpha = -INF;
        let mut best_move = None;
        let mut best_score = -INF;
        let mut first = true;
        let legal = board.legal_moves();
        let moves = self.ordered_moves(board, legal, None, 0);
        for m in moves {
            board.make_move(m);
            let result = if first {
                first = false;
                self.negamax(board, depth - 1, -INF, -alpha, 1, true)
                    .map(|s| -s)
            } else {
                match self.negamax(board, depth - 1, -alpha - 1, -alpha, 1, true) {
                    Ok(s) if -s > alpha => {
                        self.negamax(board, depth - 1, -INF, -alpha, 1, true)
                            .map(|s| -s)
                    }
                    other => other.map(|s| -s),
                }
            };
            board.unmake_move();
            let score = result?;
            if score > best_score {
                best_move = Some(m);
                best_score = score;
            }
            if score > alpha {
                alpha = score;
            }
        }
        Ok((best_move, best_score))
    }

    /// αβ剪定付きネガマックス探索。手番視点の評価値を返す。
    ///
    /// allow_null が真で条件を満たせば、ヌルムーブ剪定も行う。
    fn negamax(
        &mut self,
        board: &mut Board,
        depth: i32,
        mut alpha: i32,
        beta: i32,
        ply: i32,
        allow_null: bool,
    ) -> Result<i32, Timeout> {
        self.check_limit()?;
        if ply > 0 && board.history.iter().filter(|&&h| h == board.hash).count() >= 2 {
            return Ok(0);
        }
        if depth <= 0 {
            return self.quiescence(board, alpha, beta, ply);
        }
        let mut tt_move = None;
        let slot = &self.tt[(board.hash & TT_MASK) as usize];
        if slot.hash == board.hash {
            let e = *slot;
            if e.depth >= depth {
                if e.flag == 0 {
                    return Ok(e.value);
                }
                if e.flag == 1 && e.value >= beta {
                    return Ok(e.value);
                }
                if e.flag == 2 && e.value <= alpha {
                    return Ok(e.value);
                }
            }
            tt_move = Some(e.best_move);
        }
        let moves = board.legal_moves();
        if moves.is_empty() {
            return Ok(-MATE_SCORE + ply);
        }
        let in_check_now = board.in_check(board.turn);
        let mut depth = depth;
        if in_check_now {
            depth += 1;
        }
        // ヌルムーブ剪定: 手番を渡してもβ以上なら、この局面は十分良い
        // とみなして枝を切る。王手回避が絡む局面と詰み間際は対象外。
        if allow_null
            && !in_check_now
            && ply > 0
            && depth >= 3
            && beta.abs() < MATE_SCORE - 1000
            && board.turn as i32 * self.eval(board) >= beta
        {
            let reduction = 2 + depth / 4;
            board.make_null_move();
            let result = self.negamax(
                board,
                depth - 1 - reduction,
                -beta,
                -beta + 1,
                ply + 1,
                false,
            );
            board.unmake_move();
            if -result? >= beta {
                return Ok(beta);
            }
        }
        let alpha_orig = alpha;
        let mut best_score = -INF;
        let mut best_move = None;
        let mut first = true;
        let mut move_count = 0;
        for m in self.ordered_moves(board, moves, tt_move, ply) {
            move_count += 1;
            // LMR（後期手削減）: 並び替えで後ろの方にある静かな手は、
            // まず浅く探索し、αを超えるようなら通常の深さで探索し直す。
            // 取る手・成る手・打つ手・王手回避局面は削減しない。
            let reduce = !first
                && depth >= 3
                && move_count > 3
                && !in_check_now
                && !is_capture(board, m)
                && !move_is_promotion(m)
                && !move_is_drop(m);
            board.make_move(m);
            let result = if first {
                first = false;
                self.negamax(board, depth - 1, -beta, -alpha, ply + 1, true)
                    .map(|s| -s)
            } else if reduce {
                match self.negamax(board, depth - 2, -alpha - 1, -alpha, ply + 1, true) {
                    Ok(s) if -s > alpha => {
                        match self.negamax(board, depth - 1, -alpha - 1, -alpha, ply + 1, true)
                        {
                            Ok(s2) => {
                                let s2 = -s2;
                                if alpha < s2 && s2 < beta {
                                    self.negamax(
                                        board,
                                        depth - 1,
                                        -beta,
                                        -alpha,
                                        ply + 1,
                                        true,
                                    )
                                    .map(|s3| -s3)
                                } else {
                                    Ok(s2)
                                }
                            }
                            Err(e) => Err(e),
                        }
                    }
                    other => other.map(|s| -s),
                }
            } else {
                match self.negamax(board, depth - 1, -alpha - 1, -alpha, ply + 1, true) {
                    Ok(s) => {
                        let s = -s;
                        if alpha < s && s < beta {
                            self.negamax(board, depth - 1, -beta, -alpha, ply + 1, true)
                                .map(|s2| -s2)
                        } else {
                            Ok(s)
                        }
                    }
                    Err(e) => Err(e),
                }
            };
            board.unmake_move();
            let score = result?;
            if score > best_score {
                best_score = score;
                best_move = Some(m);
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                if !is_capture(board, m) {
                    self.record_killer(ply, m);
                    self.history[m as usize] += depth * depth;
                }
                break;
            }
        }
        let flag = if best_score <= alpha_orig {
            2
        } else if best_score >= beta {
            1
        } else {
            0
        };
        let slot = &mut self.tt[(board.hash & TT_MASK) as usize];
        if slot.hash != board.hash || depth >= slot.depth {
            *slot = TTEntry {
                hash: board.hash,
                depth,
                flag,
                value: best_score,
                best_move: best_move.unwrap_or(0),
            };
        }
        Ok(best_score)
    }

    /// 駒の取り合いに限定した静止探索。手番視点の評価値を返す。
    fn quiescence(
        &mut self,
        board: &mut Board,
        mut alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Result<i32, Timeout> {
        self.check_limit()?;
        let color = board.turn;
        if board.in_check(color) {
            let moves = board.legal_moves();
            if moves.is_empty() {
                return Ok(-MATE_SCORE + ply);
            }
            let mut best = -INF;
            for m in self.ordered_moves(board, moves, None, ply) {
                board.make_move(m);
                let result = self.quiescence(board, -beta, -alpha, ply + 1);
                board.unmake_move();
                let score = -result?;
                if score > best {
                    best = score;
                }
                if score > alpha {
                    alpha = score;
                }
                if alpha >= beta {
                    break;
                }
            }
            return Ok(best);
        }
        let stand_pat = color as i32 * self.eval(board);
        if stand_pat >= beta {
            return Ok(beta);
        }
        if stand_pat > alpha {
            alpha = stand_pat;
        }
        let mut best = stand_pat;
        let mut pseudo = Vec::new();
        board.pseudo_legal_moves(color, &mut pseudo);
        let captures: Vec<u16> = pseudo
            .into_iter()
            .filter(|&m| {
                !move_is_drop(m) && board.squares[move_to_sq(m)] != 0
            })
            .collect();
        for m in self.ordered_moves(board, captures, None, ply) {
            if !move_is_promotion(m) {
                let victim = board.squares[move_to_sq(m)];
                if stand_pat + piece_value(victim.abs()) + 200 <= alpha {
                    continue;
                }
            }
            board.make_move(m);
            if board.is_attacked(board.king_square(color), -color) {
                board.unmake_move();
                continue;
            }
            let result = self.quiescence(board, -beta, -alpha, ply + 1);
            board.unmake_move();
            let score = -result?;
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                break;
            }
        }
        Ok(best)
    }

    /// βカットを起こした静かな手を、その深さのキラー手として記録する。
    fn record_killer(&mut self, ply: i32, m: u16) {
        let ply = ply as usize;
        if self.killers.len() <= ply {
            self.killers.resize(ply + 1, [u16::MAX, u16::MAX]);
        }
        let killers = &mut self.killers[ply];
        if killers[0] == m {
            return;
        }
        killers[1] = killers[0];
        killers[0] = m;
    }

    /// 置換表の手、取る手、キラー手、履歴の順に手を優先付けする。
    fn ordered_moves(
        &self,
        board: &Board,
        mut moves: Vec<u16>,
        tt_move: Option<u16>,
        ply: i32,
    ) -> Vec<u16> {
        let killers: [u16; 2] = if ply >= 0 && (ply as usize) < self.killers.len() {
            self.killers[ply as usize]
        } else {
            [u16::MAX, u16::MAX]
        };
        let history = &self.history;
        // キーは比較のたびに計算せず、先に全手分を1回だけ計算する。
        let mut keyed: Vec<(i64, u16)> = moves
            .drain(..)
            .map(|m| {
                let mut score: i64 = 0;
                if tt_move == Some(m) {
                    score += 100_000_000;
                }
                if !move_is_drop(m) {
                    let victim = board.squares[move_to_sq(m)];
                    if victim != 0 {
                        let attacker = board.squares[move_from_sq(m) as usize];
                        score += 10_000_000
                            + piece_value(victim.abs()) as i64 * 16
                            - piece_value(attacker.abs()) as i64;
                    }
                }
                if m == killers[0] {
                    score += 1_000_000;
                } else if m == killers[1] {
                    score += 1_000_000 - 1000;
                }
                if move_is_promotion(m) {
                    score += 100_000;
                }
                score += history[m as usize] as i64;
                (score, m)
            })
            .collect();
        keyed.sort_by(|a, b| b.0.cmp(&a.0));
        keyed.into_iter().map(|(_, m)| m).collect()
    }
}

/// 盤上の駒を取る手かどうかを返す。
fn is_capture(board: &Board, m: u16) -> bool {
    !move_is_drop(m) && board.squares[move_to_sq(m)] != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{move_to_usi, STARTPOS_SFEN};

    // why: 1手詰みを見つけられることは、探索と手生成が連携して
    // 正しく動く最小の証拠になる。
    #[test]
    fn mate_in_1() {
        let mut board =
            Board::from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1");
        let mut searcher = Searcher::default();
        let (m, score) = searcher.search_bestmove(&mut board, 3, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "G*5b");
        assert!(score > MATE_SCORE - 100);
    }

    // why: 3手詰みは静止探索だけでは届かず、本探索の深さと
    // 王手延長が効いていることを示す。
    #[test]
    fn mate_in_3() {
        let mut board =
            Board::from_sfen("4k4/1S4S2/6G2/9/9/9/9/9/4K4 b GS 1");
        let mut searcher = Searcher::default();
        let (m, _score) = searcher.search_bestmove(&mut board, 5, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "G*6c");
    }

    // why: 初期局面の浅い探索は定跡手 7g7f を返し、評価が大きく
    // 偏らないことを確認する（Python版のベンチマークと一致）。
    #[test]
    fn startpos_depth4() {
        let mut board = Board::from_sfen(STARTPOS_SFEN);
        let mut searcher = Searcher::default();
        let (m, score) = searcher.search_bestmove(&mut board, 4, None, None);
        assert_eq!(move_to_usi(m.unwrap()), "7g7f");
        assert_eq!(score, 0);
    }
}
