//! 静的評価関数（Rust版）。Python版 evaluate.py と同じ計算を行う。
//! 評価値は先手視点で、歩を約100とする単位で返す。

use crate::board::{
    Board, BISHOP, DRAGON, GOLD, HAND_TYPES, HORSE, KING, KNIGHT, LANCE, PAWN,
    PKNIGHT, PLANCE, PPAWN, PSILVER, ROOK, SENTE, SILVER,
};

/// 駒種ごとの盤上の価値（Python版 PIECE_VALUES と同じ、駒種の値で引く）。
pub fn piece_value(piece_type: i8) -> i32 {
    match piece_type {
        PAWN => 100,
        LANCE => 300,
        KNIGHT => 320,
        SILVER => 440,
        GOLD => 490,
        BISHOP => 820,
        ROOK => 880,
        KING => 0,
        PPAWN | PLANCE | PKNIGHT | PSILVER => 520,
        HORSE => 1050,
        DRAGON => 1150,
        _ => 0,
    }
}

/// 駒種ごとの持ち駒の価値（Python版 HAND_VALUES と同じ）。
fn hand_value(piece_type: i8) -> i32 {
    match piece_type {
        PAWN => 110,
        LANCE => 330,
        KNIGHT => 350,
        SILVER => 470,
        GOLD => 520,
        BISHOP => 880,
        ROOK => 950,
        _ => 0,
    }
}

const DEFENDER_BONUS: i32 = 22;
const DEFENDER_BONUS_FAR: i32 = 8;
const ACTIVITY_PER_SQUARE: i32 = 4;
const PROXIMITY_PER_STEP: i32 = 3;
const BIG_PROXIMITY_PER_STEP: i32 = 2;

/// 駒種が玉の守り駒（金・銀系）かどうかを返す。
fn is_defender(piece_type: i8) -> bool {
    matches!(
        piece_type,
        GOLD | SILVER | PPAWN | PLANCE | PKNIGHT | PSILVER
    )
}

/// 玉の周囲にいる味方の金・銀系の駒の数に応じた安全度を返す。
///
/// 隣接する守り駒を強く、2マス先の守り駒を弱く数える。
fn king_safety(board: &Board, color: i8) -> i32 {
    let king_sq = board.king_square(color);
    let kx = (king_sq % 9) as i32;
    let ky = (king_sq / 9) as i32;
    let mut score = 0;
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            let dist = dx.abs().max(dy.abs());
            if dist == 0 || dist > 2 {
                continue;
            }
            let nx = kx + dx;
            let ny = ky + dy;
            if (0..9).contains(&nx) && (0..9).contains(&ny) {
                let piece = board.squares[(ny * 9 + nx) as usize];
                if piece != 0 && (piece > 0) == (color > 0) && is_defender(piece.abs()) {
                    score += if dist == 1 {
                        DEFENDER_BONUS
                    } else {
                        DEFENDER_BONUS_FAR
                    };
                }
            }
        }
    }
    score
}

/// (x, y) の駒が directions 方向へ利かせているマスの数を返す。
/// 駒にぶつかるマスまでを数え、その先は数えない。
fn slider_activity(board: &Board, x: i32, y: i32, dirs: &[(i32, i32)]) -> i32 {
    let mut count = 0;
    for &(dx, dy) in dirs {
        let mut nx = x + dx;
        let mut ny = y + dy;
        while (0..9).contains(&nx) && (0..9).contains(&ny) {
            count += 1;
            if board.squares[(ny * 9 + nx) as usize] != 0 {
                break;
            }
            nx += dx;
            ny += dy;
        }
    }
    count
}

const BISHOP_DIRS: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
const ROOK_DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// 手数から終盤度（0=序盤〜256=終盤）を返す。
///
/// 将棋は取った駒が再利用されるため駒の総量が減らず、チェス式の
/// 「残り駒量による局面判定」が使えない。代わりに手数で近似する。
fn endgame_phase(board: &Board) -> i32 {
    ((board.move_number as i32 - 40).clamp(0, 80) * 256) / 80
}

/// 局面を先手視点で評価する。正が先手有利、負が後手有利。
pub fn evaluate(board: &Board) -> i32 {
    let phase = endgame_phase(board);
    let king_sq = [board.king_square(SENTE), board.king_square(-SENTE)];
    let king_x = [(king_sq[0] % 9) as i32, (king_sq[1] % 9) as i32];
    let king_y = [(king_sq[0] / 9) as i32, (king_sq[1] / 9) as i32];
    let mut total: i32 = 0;
    for (sq, &piece) in board.squares.iter().enumerate() {
        if piece == 0 {
            continue;
        }
        let piece_type = piece.abs();
        let color = if piece > 0 { SENTE } else { -SENTE };
        let x = (sq % 9) as i32;
        let y = (sq / 9) as i32;
        let xx = if color == SENTE { x } else { 8 - x };
        let yy = if color == SENTE { y } else { 8 - y };
        let mut value = piece_value(piece_type);
        let center_file = 4 - (xx - 4).abs();
        match piece_type {
            PAWN => value += (6 - yy).max(0) * 9,
            LANCE => value += (6 - yy).max(0) * 3,
            KNIGHT => value += center_file * 3 + (5 - yy).max(0) * 2,
            SILVER => value += center_file * 4 + (5 - yy).max(0) * 2,
            GOLD | PPAWN | PLANCE | PKNIGHT | PSILVER => value += center_file * 3,
            BISHOP | HORSE => value += center_file * 5 + (4 - (yy - 4).abs()) * 2,
            ROOK => value += center_file * 3,
            DRAGON => value += center_file * 4,
            KING => {
                // 序盤は自陣に留まることを、終盤は中央へ寄ることを
                // 評価し、手数による終盤度で線形に混ぜる。
                let opening = if yy >= 4 { (yy - 4) * 10 } else { (yy - 4) * 30 };
                let endgame = (4 - (xx - 4).abs()) * 6 + (4 - (yy - 4).abs()) * 6;
                value += (opening * (256 - phase) + endgame * phase) / 256;
            }
            _ => {}
        }
        let enemy = if color == SENTE { 1 } else { 0 };
        let distance = (x - king_x[enemy]).abs() + (y - king_y[enemy]).abs();
        if distance < 6 {
            if is_defender(piece_type) {
                value += (6 - distance) * PROXIMITY_PER_STEP;
            } else if piece_type == HORSE || piece_type == DRAGON {
                value += (6 - distance) * BIG_PROXIMITY_PER_STEP;
            }
        }
        if piece_type == BISHOP || piece_type == HORSE {
            value += slider_activity(board, x, y, &BISHOP_DIRS) * ACTIVITY_PER_SQUARE;
        } else if piece_type == ROOK || piece_type == DRAGON {
            value += slider_activity(board, x, y, &ROOK_DIRS) * ACTIVITY_PER_SQUARE;
        }
        total += color as i32 * value;
    }
    for color in [SENTE, -SENTE] {
        let ci = if color == SENTE { 0 } else { 1 };
        for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
            total += color as i32 * hand_value(piece_type) * board.hands[ci][i] as i32;
        }
        total += color as i32 * king_safety(board, color);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::STARTPOS_SFEN;

    // why: 初期局面は先後対称なので評価値が0になるはずであり、
    // 対称性の崩れ（先手視点への正規化ミス）を検出できる。
    #[test]
    fn startpos_is_zero() {
        assert_eq!(evaluate(&Board::from_sfen(STARTPOS_SFEN)), 0);
    }

    // why: 持ち駒のある局面の回帰値。もとはPython版との一致確認
    // だったが、評価関数の改良（玉の安全度の拡張）で値が変わった
    // ため、改良後の値を固定して意図しない評価の変化を検出する。
    #[test]
    fn eval_with_hands_regression() {
        let sfen = "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28";
        assert_eq!(evaluate(&Board::from_sfen(sfen)), 1701);
    }
}
