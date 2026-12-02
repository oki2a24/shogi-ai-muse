//! プロパティテストの土台（テスト専用、ADR-0007）。
//!
//! 決定的な乱数生成器でランダム対局（初期局面から合法手を一様に
//! 選んで進めた手順）を生成し、その全局面で不変条件（プロパティ）
//! を検証するための部品を提供する。検証は局面ごとに逐次行うため、
//! 失敗した時点で手元にある手順のプレフィックスが、そのまま
//! 最短の再現手順になる（プレフィックス縮小）。
//!
//! 失敗時はシード・手数・SFEN・手順（USI 表記）を報告する。
//! シードが固定されているため失敗は再現可能で、報告された手順は
//! 具体例テストとして固定できる。

use crate::board::{move_to_usi, Board, STARTPOS_SFEN};
use crate::nnue::Rng;

/// ランダム対局を 1 局分生成し、手順を返す。
///
/// 初期局面から合法手を一様に選んで進める。合法手が尽きる
/// （詰み）か `max_plies` 手に達したら止める。生成はシードで
/// 決定的に決まる。
pub fn random_playout(seed: u64, max_plies: usize) -> Vec<u16> {
    let mut rng = Rng::new(seed);
    let mut board = Board::from_sfen(STARTPOS_SFEN);
    let mut moves = Vec::new();
    while moves.len() < max_plies {
        let legal = board.legal_moves();
        if legal.is_empty() {
            break;
        }
        let m = legal[rng.below(legal.len())];
        board.make_move(m);
        moves.push(m);
    }
    moves
}

/// 手順を初期局面から再生し、到達した局面を返す。
pub fn board_after(moves: &[u16]) -> Board {
    let mut board = Board::from_sfen(STARTPOS_SFEN);
    for &m in moves {
        board.make_move(m);
    }
    board
}

/// 局面を 180 度回転し、先後を入れ替えた局面を返す。
///
/// 評価値の対称性（反転した局面では符号が反転する）の検証用。
/// 盤・持ち駒・手番を入れ替えた後、SFEN を経由してハッシュや
/// 玉の位置などの派生状態を再計算させる。
pub fn flip_board(board: &Board) -> Board {
    let mut flipped = Board::default();
    for sq in 0..81 {
        flipped.squares[80 - sq] = -board.squares[sq];
    }
    flipped.hands[0] = board.hands[1];
    flipped.hands[1] = board.hands[0];
    flipped.turn = -board.turn;
    flipped.move_number = board.move_number;
    Board::from_sfen(&flipped.to_sfen())
}

/// 手順を USI 表記の空白区切り文字列にする（失敗報告用）。
pub fn usi_history(moves: &[u16]) -> String {
    moves
        .iter()
        .map(|&m| move_to_usi(m))
        .collect::<Vec<_>>()
        .join(" ")
}

/// ランダム対局の全局面（初期局面を含む）で性質を検証する。
///
/// `check` は局面ごとに呼ばれ、性質が崩れていれば `Err` に
/// 違反の内容を入れて返す。違反があれば、シード・手数・SFEN・
/// 手順を添えて panic する。手順は失敗局面までの最短プレフィックス
/// であり、そのまま再現手順になる。
pub fn check_playout(
    seed: u64,
    max_plies: usize,
    mut check: impl FnMut(&mut Board) -> Result<(), String>,
) {
    let moves = random_playout(seed, max_plies);
    let mut board = Board::from_sfen(STARTPOS_SFEN);
    for ply in 0..=moves.len() {
        let sfen = board.to_sfen();
        if let Err(what) = check(&mut board) {
            panic!(
                "プロパティ違反: {what}\nseed={seed} ply={ply}\nsfen={sfen}\nmoves={}",
                usi_history(&moves[..ply])
            );
        }
        if ply < moves.len() {
            board.make_move(moves[ply]);
        }
    }
}
