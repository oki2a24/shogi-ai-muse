//! 静的評価関数（Rust版）。Python版 evaluate.py と同じ計算を行う。
//! 評価値は先手視点で、歩を約100とする単位で返す。
//!
//! 評価は「特徴量×重み」の内積として表す。特徴量は先手分から後手分を
//! 引いた符号付きの集計であり、重みを差し替えれば評価を調整できる。
//! 重みの初期値は従来の手作業の定数と一致し、評価値は従来と同一になる。

use crate::board::{
    Board, BISHOP, DRAGON, GOLD, HAND_TYPES, HORSE, KING, KNIGHT, LANCE, PAWN,
    PKNIGHT, PLANCE, PPAWN, PSILVER, ROOK, SENTE, SILVER,
};

/// 特徴量と重みの個数。
pub const N_WEIGHTS: usize = 37;

// 特徴量の添字。意味は extract_features の実装と DEFAULT_WEIGHTS を参照。
const F_PAWN: usize = 0;
const F_LANCE: usize = 1;
const F_KNIGHT: usize = 2;
const F_SILVER: usize = 3;
const F_GOLD: usize = 4;
const F_BISHOP: usize = 5;
const F_ROOK: usize = 6;
const F_PPAWN: usize = 7;
const F_PLANCE: usize = 8;
const F_PKNIGHT: usize = 9;
const F_PSILVER: usize = 10;
const F_HORSE: usize = 11;
const F_DRAGON: usize = 12;
const F_HAND_PAWN: usize = 13;
const F_HAND_LANCE: usize = 14;
const F_HAND_KNIGHT: usize = 15;
const F_HAND_SILVER: usize = 16;
const F_HAND_GOLD: usize = 17;
const F_HAND_BISHOP: usize = 18;
const F_HAND_ROOK: usize = 19;
const F_PAWN_ADVANCE: usize = 20;
const F_LANCE_ADVANCE: usize = 21;
const F_KNIGHT_CENTER: usize = 22;
const F_KNIGHT_ADVANCE: usize = 23;
const F_SILVER_CENTER: usize = 24;
const F_SILVER_ADVANCE: usize = 25;
const F_GOLD_CENTER: usize = 26;
const F_BISHOP_CENTER: usize = 27;
const F_BISHOP_VERTICAL: usize = 28;
const F_ROOK_CENTER: usize = 29;
const F_DRAGON_CENTER: usize = 30;
const F_KING_DEEP: usize = 31;
const F_KING_ADVANCED: usize = 32;
const F_DEFENDER_PROXIMITY: usize = 33;
const F_BIG_PROXIMITY: usize = 34;
const F_SLIDER_ACTIVITY: usize = 35;
const F_KING_SAFETY: usize = 36;

/// 既定の重み。従来の手作業定数と一致する。
pub const DEFAULT_WEIGHTS: [i32; N_WEIGHTS] = [
    100, 300, 320, 440, 490, 820, 880, // 盤上の駒価値 P L N S G B R
    520, 520, 520, 520, 1050, 1150, // 成り駒 +P +L +N +S 馬 龍
    110, 330, 350, 470, 520, 880, 950, // 持ち駒 P L N S G B R
    9, 3, // 歩・香の前進
    3, 2, // 桂の中央・前進
    4, 2, // 銀の中央・前進
    3, // 金系の中央
    5, 2, // 角系の中央・縦位置
    3, 4, // 飛・龍の中央
    10, 30, // 玉の自陣深さ・敵陣側
    3, 2, // 守り駒・大駒の敵玉への接近
    4, // 大駒の利き数
    22, // 玉の安全度（隣接する守り駒1枚あたり）
];

/// 駒種ごとの盤上の価値（Python版 PIECE_VALUES と同じ、駒種の値で引く）。
pub fn piece_value(piece_type: i8) -> i32 {
    match piece_type {
        PAWN => DEFAULT_WEIGHTS[F_PAWN],
        LANCE => DEFAULT_WEIGHTS[F_LANCE],
        KNIGHT => DEFAULT_WEIGHTS[F_KNIGHT],
        SILVER => DEFAULT_WEIGHTS[F_SILVER],
        GOLD => DEFAULT_WEIGHTS[F_GOLD],
        BISHOP => DEFAULT_WEIGHTS[F_BISHOP],
        ROOK => DEFAULT_WEIGHTS[F_ROOK],
        KING => 0,
        PPAWN => DEFAULT_WEIGHTS[F_PPAWN],
        PLANCE => DEFAULT_WEIGHTS[F_PLANCE],
        PKNIGHT => DEFAULT_WEIGHTS[F_PKNIGHT],
        PSILVER => DEFAULT_WEIGHTS[F_PSILVER],
        HORSE => DEFAULT_WEIGHTS[F_HORSE],
        DRAGON => DEFAULT_WEIGHTS[F_DRAGON],
        _ => 0,
    }
}

/// 駒種が玉の守り駒（金・銀系）かどうかを返す。
fn is_defender(piece_type: i8) -> bool {
    matches!(
        piece_type,
        GOLD | SILVER | PPAWN | PLANCE | PKNIGHT | PSILVER
    )
}

/// 玉の周囲にいる味方の金・銀系の駒の数を返す。
fn count_king_defenders(board: &Board, color: i8) -> i32 {
    let king_sq = board.king_square(color);
    let kx = (king_sq % 9) as i32;
    let ky = (king_sq / 9) as i32;
    let mut count = 0;
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = kx + dx;
            let ny = ky + dy;
            if (0..9).contains(&nx) && (0..9).contains(&ny) {
                let piece = board.squares[(ny * 9 + nx) as usize];
                if piece != 0 && (piece > 0) == (color > 0) && is_defender(piece.abs()) {
                    count += 1;
                }
            }
        }
    }
    count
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

/// 局面の特徴量を先手視点の符号付きで集計する。
/// 評価値は重みとの内積であり、DEFAULT_WEIGHTS では従来の評価と一致する。
pub fn extract_features(board: &Board) -> [i32; N_WEIGHTS] {
    let mut f = [0i32; N_WEIGHTS];
    let king_sq = [board.king_square(SENTE), board.king_square(-SENTE)];
    let king_x = [(king_sq[0] % 9) as i32, (king_sq[1] % 9) as i32];
    let king_y = [(king_sq[0] / 9) as i32, (king_sq[1] / 9) as i32];
    for (sq, &piece) in board.squares.iter().enumerate() {
        if piece == 0 {
            continue;
        }
        let piece_type = piece.abs();
        let color = if piece > 0 { SENTE } else { -SENTE };
        let sign = color as i32;
        let x = (sq % 9) as i32;
        let y = (sq / 9) as i32;
        let xx = if color == SENTE { x } else { 8 - x };
        let yy = if color == SENTE { y } else { 8 - y };
        let center_file = 4 - (xx - 4).abs();
        match piece_type {
            PAWN => {
                f[F_PAWN] += sign;
                f[F_PAWN_ADVANCE] += sign * (6 - yy).max(0);
            }
            LANCE => {
                f[F_LANCE] += sign;
                f[F_LANCE_ADVANCE] += sign * (6 - yy).max(0);
            }
            KNIGHT => {
                f[F_KNIGHT] += sign;
                f[F_KNIGHT_CENTER] += sign * center_file;
                f[F_KNIGHT_ADVANCE] += sign * (5 - yy).max(0);
            }
            SILVER => {
                f[F_SILVER] += sign;
                f[F_SILVER_CENTER] += sign * center_file;
                f[F_SILVER_ADVANCE] += sign * (5 - yy).max(0);
            }
            GOLD => {
                f[F_GOLD] += sign;
                f[F_GOLD_CENTER] += sign * center_file;
            }
            PPAWN => {
                f[F_PPAWN] += sign;
                f[F_GOLD_CENTER] += sign * center_file;
            }
            PLANCE => {
                f[F_PLANCE] += sign;
                f[F_GOLD_CENTER] += sign * center_file;
            }
            PKNIGHT => {
                f[F_PKNIGHT] += sign;
                f[F_GOLD_CENTER] += sign * center_file;
            }
            PSILVER => {
                f[F_PSILVER] += sign;
                f[F_GOLD_CENTER] += sign * center_file;
            }
            BISHOP => {
                f[F_BISHOP] += sign;
                f[F_BISHOP_CENTER] += sign * center_file;
                f[F_BISHOP_VERTICAL] += sign * (4 - (yy - 4).abs());
                f[F_SLIDER_ACTIVITY] += sign * slider_activity(board, x, y, &BISHOP_DIRS);
            }
            HORSE => {
                f[F_HORSE] += sign;
                f[F_BISHOP_CENTER] += sign * center_file;
                f[F_BISHOP_VERTICAL] += sign * (4 - (yy - 4).abs());
                f[F_SLIDER_ACTIVITY] += sign * slider_activity(board, x, y, &BISHOP_DIRS);
            }
            ROOK => {
                f[F_ROOK] += sign;
                f[F_ROOK_CENTER] += sign * center_file;
                f[F_SLIDER_ACTIVITY] += sign * slider_activity(board, x, y, &ROOK_DIRS);
            }
            DRAGON => {
                f[F_DRAGON] += sign;
                f[F_DRAGON_CENTER] += sign * center_file;
                f[F_SLIDER_ACTIVITY] += sign * slider_activity(board, x, y, &ROOK_DIRS);
            }
            KING => {
                f[F_KING_DEEP] += sign * (yy - 4).max(0);
                f[F_KING_ADVANCED] += sign * (yy - 4).min(0);
            }
            _ => {}
        }
        let enemy = if color == SENTE { 1 } else { 0 };
        let distance = (x - king_x[enemy]).abs() + (y - king_y[enemy]).abs();
        if distance < 6 {
            if is_defender(piece_type) {
                f[F_DEFENDER_PROXIMITY] += sign * (6 - distance);
            } else if piece_type == HORSE || piece_type == DRAGON {
                f[F_BIG_PROXIMITY] += sign * (6 - distance);
            }
        }
    }
    for color in [SENTE, -SENTE] {
        let ci = if color == SENTE { 0 } else { 1 };
        let sign = color as i32;
        for (i, &piece_type) in HAND_TYPES.iter().enumerate() {
            let idx = match piece_type {
                PAWN => F_HAND_PAWN,
                LANCE => F_HAND_LANCE,
                KNIGHT => F_HAND_KNIGHT,
                SILVER => F_HAND_SILVER,
                GOLD => F_HAND_GOLD,
                BISHOP => F_HAND_BISHOP,
                ROOK => F_HAND_ROOK,
                _ => continue,
            };
            f[idx] += sign * board.hands[ci][i] as i32;
        }
        f[F_KING_SAFETY] += sign * count_king_defenders(board, color);
    }
    f
}

/// 重みを指定して局面を先手視点で評価する。
pub fn evaluate_weighted(board: &Board, weights: &[i32; N_WEIGHTS]) -> i32 {
    let f = extract_features(board);
    f.iter().zip(weights.iter()).map(|(a, b)| a * b).sum()
}

/// 局面を先手視点で評価する。正が先手有利、負が後手有利。
pub fn evaluate(board: &Board) -> i32 {
    evaluate_weighted(board, &DEFAULT_WEIGHTS)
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

    // why: 特徴量は先手分から後手分を引いた符号付き集計なので、
    // 対称な初期局面では全特徴量が0になるはずである。
    #[test]
    fn startpos_features_are_zero() {
        let f = extract_features(&Board::from_sfen(STARTPOS_SFEN));
        assert!(f.iter().all(|&v| v == 0));
    }

    // why: Python版で不一致が見つかった持ち駒のある局面を使い、
    // 持ち駒評価の添字ミスを再発させない。
    #[test]
    fn eval_with_hands_matches_python() {
        let sfen = "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28";
        assert_eq!(evaluate(&Board::from_sfen(sfen)), 1709);
    }

    // why: 駒種ごとの盤上の価値と位置項を1つずつ切り分けて確認し、
    // 駒価値の取り違えや位置項の係数ミスを検出できるようにする。
    // 玉同士の項が相殺する配置（5aと5i）を使い、対象の駒は中央に置く。
    #[test]
    fn piece_values_at_center() {
        let cases = [
            ("4k4/9/9/9/4P4/9/9/9/4K4 b - 1", 118),
            ("4k4/9/9/9/4L4/9/9/9/4K4 b - 1", 306),
            ("4k4/9/9/9/4N4/9/9/9/4K4 b - 1", 334),
            ("4k4/9/9/9/4S4/9/9/9/4K4 b - 1", 464),
            ("4k4/9/9/9/4G4/9/9/9/4K4 b - 1", 508),
            ("4k4/9/9/9/4B4/9/9/9/4K4 b - 1", 912),
            ("4k4/9/9/9/4R4/9/9/9/4K4 b - 1", 956),
            ("4k4/9/9/9/4+P4/9/9/9/4K4 b - 1", 538),
            ("4k4/9/9/9/4+B4/9/9/9/4K4 b - 1", 1146),
            ("4k4/9/9/9/4+R4/9/9/9/4K4 b - 1", 1234),
        ];
        for (sfen, expected) in cases {
            assert_eq!(evaluate(&Board::from_sfen(sfen)), expected, "{sfen}");
        }
    }

    // why: 持ち駒の価値は盤上の価値と別表であり、全種1枚ずつの合計と
    // 枚数の効き、後手の持ち駒が負になることを確認する。
    #[test]
    fn hand_piece_values() {
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b RBGSNLP 1")),
            3610
        );
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b 2P 1")),
            220
        );
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b r 1")),
            -950
        );
    }

    // why: 玉の安全度は隣接する金銀系の守り駒を数える。先手・後手
    // どちらの玉でも守り駒1枚で金自身の評価に22が加わることを
    // 確認し、先後や符号の取り違えを検出する。
    #[test]
    fn king_safety_counts_adjacent_defenders() {
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/9/9/9/9/9/5G3/4K4 b - 1")),
            521
        );
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/3g5/9/9/9/9/9/9/4K4 b - 1")),
            -521
        );
    }

    // why: 大駒の利き数は遮る駒の手前までを数える。角の斜めを歩で
    // 遮った場合に利き数が減ることを、歩自身の評価と合わせて確認する。
    #[test]
    fn slider_activity_stops_at_blocker() {
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/6P2/9/4B4/9/9/9/4K4 b - 1")),
            1040
        );
    }

    // why: 歩の前進ボーナスと、敵玉への接近ボーナスの境界
    // （距離6では加算されない）を確認する。
    #[test]
    fn pawn_advance_and_proximity_boundary() {
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/4P4/9/9/9/9/9/4K4 b - 1")),
            136
        );
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/4P4/9/9/9/9/9/9/4K4 b - 1")),
            145
        );
        assert_eq!(
            evaluate(&Board::from_sfen("4k4/9/9/9/9/9/4S4/9/4K4 b - 1")),
            456
        );
    }
}
