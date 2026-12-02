//! 静的評価関数（Rust版）。Python版 evaluate.py と同じ計算を行う。
//! 評価値は先手視点で、歩を約100とする単位で返す。
//!
//! 評価は「特徴量×重み」の内積として表す。盤上の駒は駒種ごとの
//! 駒位置テーブル（PST: 段×左右対称化した筋の45マス）で評価し、
//! 持ち駒・敵玉への接近・大駒の利き・玉の安全度は個別の特徴量で
//! 評価する。特徴量は先手分から後手分を引いた符号付きの集計であり、
//! 重みを差し替えれば評価を調整できる。
//!
//! PSTの初期値は、従来の37特徴の線形評価（駒価値＋前進・中央などの
//! 集計項）と全局面で一致するよう、集計項をマスごとに畳み込んで
//! 構成してある。したがって初期状態の評価値は従来と同一である。

use crate::board::{
    Board, BISHOP, DRAGON, GOLD, HAND_TYPES, HORSE, KING, KNIGHT, LANCE, PAWN, PKNIGHT, PLANCE,
    PPAWN, PSILVER, ROOK, SENTE, SILVER,
};

/// 特徴量と重みの個数。
pub const N_WEIGHTS: usize = 641;

/// PSTの駒種数（玉を含む）。
const PST_TYPES: usize = 14;
/// PSTのマス数（9段×左右対称化した5筋）。
const PST_SQUARES: usize = 45;
/// 持ち駒特徴量の開始添字。
const F_HAND_PAWN: usize = PST_TYPES * PST_SQUARES;
const F_HAND_LANCE: usize = F_HAND_PAWN + 1;
const F_HAND_KNIGHT: usize = F_HAND_PAWN + 2;
const F_HAND_SILVER: usize = F_HAND_PAWN + 3;
const F_HAND_GOLD: usize = F_HAND_PAWN + 4;
const F_HAND_BISHOP: usize = F_HAND_PAWN + 5;
const F_HAND_ROOK: usize = F_HAND_PAWN + 6;
/// 敵玉に近い守り駒へのボーナス（距離の線形）。
const F_DEFENDER_PROXIMITY: usize = F_HAND_PAWN + 7;
/// 敵玉に近い馬・龍へのボーナス（距離の線形）。
const F_BIG_PROXIMITY: usize = F_HAND_PAWN + 8;
/// 大駒の利き数。
const F_SLIDER_ACTIVITY: usize = F_HAND_PAWN + 9;
/// 玉の安全度（隣接する守り駒1枚あたり）。
const F_KING_SAFETY: usize = F_HAND_PAWN + 10;

/// 駒種をPSTの種別添字（0..14）に変換する。対象外は None。
fn pst_type_index(piece_type: i8) -> Option<usize> {
    match piece_type {
        PAWN => Some(0),
        LANCE => Some(1),
        KNIGHT => Some(2),
        SILVER => Some(3),
        GOLD => Some(4),
        BISHOP => Some(5),
        ROOK => Some(6),
        PPAWN => Some(7),
        PLANCE => Some(8),
        PKNIGHT => Some(9),
        PSILVER => Some(10),
        HORSE => Some(11),
        DRAGON => Some(12),
        KING => Some(13),
        _ => None,
    }
}

/// 既定の重み。PST部分は「駒種（歩・香・桂・銀・金・角・飛・と・
/// 成香・成桂・成銀・馬・龍・玉）×段（1段目から9段目）×左右対称化
/// した筋（1・9筋から5筋）」の順に並ぶ。初期値は従来評価と一致する。
pub const DEFAULT_WEIGHTS: [i32; N_WEIGHTS] = [
    // 歩 PAWN
    154, 154, 154, 154, 154, 145, 145, 145, 145, 145, 136, 136, 136, 136, 136, 127, 127, 127, 127,
    127, 118, 118, 118, 118, 118, 109, 109, 109, 109, 109, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100, 100, 100, 100, 100, 100, // 香 LANCE
    318, 318, 318, 318, 318, 315, 315, 315, 315, 315, 312, 312, 312, 312, 312, 309, 309, 309, 309,
    309, 306, 306, 306, 306, 306, 303, 303, 303, 303, 303, 300, 300, 300, 300, 300, 300, 300, 300,
    300, 300, 300, 300, 300, 300, 300, // 桂 KNIGHT
    330, 333, 336, 339, 342, 328, 331, 334, 337, 340, 326, 329, 332, 335, 338, 324, 327, 330, 333,
    336, 322, 325, 328, 331, 334, 320, 323, 326, 329, 332, 320, 323, 326, 329, 332, 320, 323, 326,
    329, 332, 320, 323, 326, 329, 332, // 銀 SILVER
    450, 454, 458, 462, 466, 448, 452, 456, 460, 464, 446, 450, 454, 458, 462, 444, 448, 452, 456,
    460, 442, 446, 450, 454, 458, 440, 444, 448, 452, 456, 440, 444, 448, 452, 456, 440, 444, 448,
    452, 456, 440, 444, 448, 452, 456, // 金 GOLD
    490, 493, 496, 499, 502, 490, 493, 496, 499, 502, 490, 493, 496, 499, 502, 490, 493, 496, 499,
    502, 490, 493, 496, 499, 502, 490, 493, 496, 499, 502, 490, 493, 496, 499, 502, 490, 493, 496,
    499, 502, 490, 493, 496, 499, 502, // 角 BISHOP
    820, 825, 830, 835, 840, 822, 827, 832, 837, 842, 824, 829, 834, 839, 844, 826, 831, 836, 841,
    846, 828, 833, 838, 843, 848, 826, 831, 836, 841, 846, 824, 829, 834, 839, 844, 822, 827, 832,
    837, 842, 820, 825, 830, 835, 840, // 飛 ROOK
    880, 883, 886, 889, 892, 880, 883, 886, 889, 892, 880, 883, 886, 889, 892, 880, 883, 886, 889,
    892, 880, 883, 886, 889, 892, 880, 883, 886, 889, 892, 880, 883, 886, 889, 892, 880, 883, 886,
    889, 892, 880, 883, 886, 889, 892, // と PPAWN
    520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529,
    532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526,
    529, 532, 520, 523, 526, 529, 532, // 成香 PLANCE
    520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529,
    532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526,
    529, 532, 520, 523, 526, 529, 532, // 成桂 PKNIGHT
    520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529,
    532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526,
    529, 532, 520, 523, 526, 529, 532, // 成銀 PSILVER
    520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529,
    532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526, 529, 532, 520, 523, 526,
    529, 532, 520, 523, 526, 529, 532, // 馬 HORSE
    1050, 1055, 1060, 1065, 1070, 1052, 1057, 1062, 1067, 1072, 1054, 1059, 1064, 1069, 1074, 1056,
    1061, 1066, 1071, 1076, 1058, 1063, 1068, 1073, 1078, 1056, 1061, 1066, 1071, 1076, 1054, 1059,
    1064, 1069, 1074, 1052, 1057, 1062, 1067, 1072, 1050, 1055, 1060, 1065, 1070,
    // 龍 DRAGON
    1150, 1154, 1158, 1162, 1166, 1150, 1154, 1158, 1162, 1166, 1150, 1154, 1158, 1162, 1166, 1150,
    1154, 1158, 1162, 1166, 1150, 1154, 1158, 1162, 1166, 1150, 1154, 1158, 1162, 1166, 1150, 1154,
    1158, 1162, 1166, 1150, 1154, 1158, 1162, 1166, 1150, 1154, 1158, 1162, 1166,
    // 玉 KING
    -120, -120, -120, -120, -120, -90, -90, -90, -90, -90, -60, -60, -60, -60, -60, -30, -30, -30,
    -30, -30, 0, 0, 0, 0, 0, 10, 10, 10, 10, 10, 20, 20, 20, 20, 20, 30, 30, 30, 30, 30, 40, 40,
    40, 40, 40, // 持ち駒 P L N S G B R
    110, 330, 350, 470, 520, 880, 950,
    // 守り駒接近, 大駒接近, 大駒の利き, 玉の安全度
    3, 2, 4, 22,
];

/// 駒種ごとの盤上の基本価値（Python版 PIECE_VALUES と同じ）。
/// SEEや探索の目安に使う値であり、評価のPSTとは独立に定義する。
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
        PPAWN => 520,
        PLANCE => 520,
        PKNIGHT => 520,
        PSILVER => 520,
        HORSE => 1050,
        DRAGON => 1150,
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
        // PSTは左右対称を仮定し、筋は min(xx, 8-xx) に畳む。
        let cx = xx.min(8 - xx);
        if let Some(t) = pst_type_index(piece_type) {
            f[t * PST_SQUARES + (yy * 5 + cx) as usize] += sign;
        }
        match piece_type {
            BISHOP | HORSE => {
                f[F_SLIDER_ACTIVITY] += sign * slider_activity(board, x, y, &BISHOP_DIRS);
            }
            ROOK | DRAGON => {
                f[F_SLIDER_ACTIVITY] += sign * slider_activity(board, x, y, &ROOK_DIRS);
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
///
/// 特徴量配列を経由せず、盤面走査の中で重みとの積を直接累積する。
/// 特徴量の大半は0なので、641要素の内積を毎回計算するより速い。
/// 計算内容は evaluate_weighted(board, &DEFAULT_WEIGHTS) と同一である。
pub fn evaluate(board: &Board) -> i32 {
    let w = &DEFAULT_WEIGHTS;
    let mut score = 0i32;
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
        let cx = xx.min(8 - xx);
        if let Some(t) = pst_type_index(piece_type) {
            score += sign * w[t * PST_SQUARES + (yy * 5 + cx) as usize];
        }
        match piece_type {
            BISHOP | HORSE => {
                score += sign * w[F_SLIDER_ACTIVITY] * slider_activity(board, x, y, &BISHOP_DIRS);
            }
            ROOK | DRAGON => {
                score += sign * w[F_SLIDER_ACTIVITY] * slider_activity(board, x, y, &ROOK_DIRS);
            }
            _ => {}
        }
        let enemy = if color == SENTE { 1 } else { 0 };
        let distance = (x - king_x[enemy]).abs() + (y - king_y[enemy]).abs();
        if distance < 6 {
            if is_defender(piece_type) {
                score += sign * w[F_DEFENDER_PROXIMITY] * (6 - distance);
            } else if piece_type == HORSE || piece_type == DRAGON {
                score += sign * w[F_BIG_PROXIMITY] * (6 - distance);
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
            score += sign * w[idx] * board.hands[ci][i] as i32;
        }
        score += sign * w[F_KING_SAFETY] * count_king_defenders(board, color);
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::STARTPOS_SFEN;
    use crate::testutil::{check_playout, flip_board};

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

    // why: 評価は先手視点の符号付き集計であり、局面を180度回転
    // して先後を入れ替えれば評価値の符号が反転するはずである。
    // 初期局面の0だけでは非対称な局面の片側計算ミス（接近や
    // 玉の安全度など、片方の玉だけを見る特徴量）を検出できない
    // ため、ランダム対局の全局面で保証する。反転を2回かけると
    // 元に戻ることもあわせて確認し、反転ヘルパ自体の誤りを除く。
    #[test]
    fn prop_evaluate_flips_sign_on_flipped_board() {
        for seed in 1..=8 {
            check_playout(seed, 200, |board| {
                let flipped = flip_board(board);
                if flip_board(&flipped).to_sfen() != board.to_sfen() {
                    return Err("反転を2回かけても局面が戻らない".to_string());
                }
                let original = evaluate(board);
                let mirrored = evaluate(&flipped);
                if original != -mirrored {
                    return Err(format!(
                        "反転局面で評価値の符号が反転しない: 元={original} 反転={mirrored}"
                    ));
                }
                Ok(())
            });
        }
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

    // why: PSTは同じ駒でもマスによって異なる値を持つ。歩の段だけが
    // 違う2局面で評価が変わることで、マスを区別できているか確認する。
    #[test]
    fn pst_distinguishes_squares() {
        let a = evaluate(&Board::from_sfen("4k4/9/9/9/4P4/9/9/9/4K4 b - 1"));
        let b = evaluate(&Board::from_sfen("4k4/9/9/4P4/9/9/9/9/4K4 b - 1"));
        assert_eq!(a, 118);
        assert_eq!(b, 127);
    }

    // why: evaluate は高速化のため特徴量配列を経由せず直接累積する。
    // 特徴量経由の evaluate_weighted と一致しなければ、高速化の
    // 実装ミスで評価がずれるため、持ち駒と大駒を含む局面で確認する。
    #[test]
    fn evaluate_matches_weighted() {
        for sfen in [
            STARTPOS_SFEN,
            "lns1k4/3ggs3/p2pp4/1r4ppp/1p1S5/3l1PP2/PP+BPPp1P1/3KSR3/LN1GG4 w BNLPn2p 28",
            "ln1gkgsnl/1r5b1/pp1pppppp/2p3P2/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL w - 1",
        ] {
            let board = Board::from_sfen(sfen);
            assert_eq!(
                evaluate(&board),
                evaluate_weighted(&board, &DEFAULT_WEIGHTS)
            );
        }
    }

    // why: piece_value はSEEと順序付けの基礎であり、駒種ごとの値を
    // 全種固定しないと、特定の駒種の値の取り違え（match の腕の
    // 欠落など）を検出できない。
    #[test]
    fn piece_value_covers_all_types() {
        assert_eq!(piece_value(PAWN), 100);
        assert_eq!(piece_value(LANCE), 300);
        assert_eq!(piece_value(KNIGHT), 320);
        assert_eq!(piece_value(SILVER), 440);
        assert_eq!(piece_value(GOLD), 490);
        assert_eq!(piece_value(BISHOP), 820);
        assert_eq!(piece_value(ROOK), 880);
        assert_eq!(piece_value(KING), 0);
        assert_eq!(piece_value(PPAWN), 520);
        assert_eq!(piece_value(PLANCE), 520);
        assert_eq!(piece_value(PKNIGHT), 520);
        assert_eq!(piece_value(PSILVER), 520);
        assert_eq!(piece_value(HORSE), 1050);
        assert_eq!(piece_value(DRAGON), 1150);
        assert_eq!(piece_value(0), 0);
        assert_eq!(piece_value(99), 0);
    }

    // why: PSTの種別添字は駒種ごとに一意でなければならず、成り駒の
    // 対応が欠けると、その駒が評価から静かに消える。
    #[test]
    fn pst_type_index_covers_all_types() {
        let types = [
            PAWN, LANCE, KNIGHT, SILVER, GOLD, BISHOP, ROOK, PPAWN, PLANCE, PKNIGHT, PSILVER,
            HORSE, DRAGON, KING,
        ];
        for (i, t) in types.iter().enumerate() {
            assert_eq!(pst_type_index(*t), Some(i), "piece {t}");
        }
        assert_eq!(pst_type_index(0), None);
    }

    // why: 玉のPSTは敵陣側の行が負の値であり、符号が反転すると
    // 「玉が敵陣にいるほど良い」という逆転した評価になる。
    // ラウンド14で従来評価と一致させた初期値の契約として固定する。
    #[test]
    fn king_pst_negative_rows() {
        let base = 13 * PST_SQUARES;
        for (row, expected) in [(0, -120), (1, -90), (2, -60), (3, -30)] {
            for cx in 0..5 {
                assert_eq!(DEFAULT_WEIGHTS[base + row * 5 + cx], expected);
            }
        }
    }

    // why: 特徴量の集計は評価の土台であり、成り駒のPST行・持ち駒・
    // 大駒の利き・接近ボーナスを特徴量の段階で固定しないと、
    // evaluate の合計値だけではどの項が壊れたか分からない。
    #[test]
    fn extract_features_components() {
        // 成り駒は専用のPST行に立つ（中央のマスは行内の添字24）
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4+L4/9/9/9/4K4 b - 1"));
        assert_eq!(f[8 * PST_SQUARES + 24], 1);
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4+N4/9/9/9/4K4 b - 1"));
        assert_eq!(f[9 * PST_SQUARES + 24], 1);
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4+S4/9/9/9/4K4 b - 1"));
        assert_eq!(f[10 * PST_SQUARES + 24], 1);
        // 持ち駒は種別ごとの特徴量に、先手は正・後手は負で立つ
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b RBGSNLP 1"));
        for idx in [
            F_HAND_PAWN,
            F_HAND_LANCE,
            F_HAND_KNIGHT,
            F_HAND_SILVER,
            F_HAND_GOLD,
            F_HAND_BISHOP,
            F_HAND_ROOK,
        ] {
            assert_eq!(f[idx], 1, "hand feature {idx}");
        }
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b p 1"));
        assert_eq!(f[F_HAND_PAWN], -1);
        // 大駒の利きは遮る駒のマスまで数える（中央の角・飛は16マス）
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4B4/9/9/9/4K4 b - 1"));
        assert_eq!(f[F_SLIDER_ACTIVITY], 16);
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4R4/9/9/9/4K4 b - 1"));
        assert_eq!(f[F_SLIDER_ACTIVITY], 16);
        // 敵玉への接近: 距離4の金は (6-4)=2、距離4の龍は大駒接近に2。
        // 距離5は1、距離6は境界の外で加算されない。
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4G4/9/9/9/4K4 b - 1"));
        assert_eq!(f[F_DEFENDER_PROXIMITY], 2);
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/4+R4/9/9/9/4K4 b - 1"));
        assert_eq!(f[F_BIG_PROXIMITY], 2);
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/9/4S4/9/9/4K4 b - 1"));
        assert_eq!(f[F_DEFENDER_PROXIMITY], 1);
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/9/9/4S4/9/4K4 b - 1"));
        assert_eq!(f[F_DEFENDER_PROXIMITY], 0);
    }

    // why: 玉の安全度は「隣接する味方の金銀系」だけを数える。
    // 敵駒・非守り駒・2マス先を数えると安全度が水増しされ、
    // 評価が歪むため、数える条件を直接固定する。
    #[test]
    fn count_king_defenders_conditions() {
        let b = Board::from_sfen("4k4/9/9/9/9/9/9/9/4KG3 b - 1");
        assert_eq!(count_king_defenders(&b, SENTE), 1);
        let b = Board::from_sfen("4k4/9/9/9/9/9/9/9/3SKG3 b - 1");
        assert_eq!(count_king_defenders(&b, SENTE), 2);
        // 敵の金が隣接しても数えない
        let b = Board::from_sfen("4k4/9/9/9/9/9/9/5g3/4K4 b - 1");
        assert_eq!(count_king_defenders(&b, SENTE), 0);
        // 歩は守り駒ではない
        let b = Board::from_sfen("4k4/9/9/9/9/9/9/9/4KP3 b - 1");
        assert_eq!(count_king_defenders(&b, SENTE), 0);
        // 2マス先の金は数えない
        let b = Board::from_sfen("4k4/9/9/9/9/9/5G3/9/4K4 b - 1");
        assert_eq!(count_king_defenders(&b, SENTE), 0);
        // 隅の玉では盤外を除いて数える
        let b = Board::from_sfen("4k4/9/9/9/9/9/9/8G/7GK b - 1");
        assert_eq!(count_king_defenders(&b, SENTE), 2);
    }

    // why: 玉の座標は先手・後手の両方について正しくなければならず、
    // 後手の守り駒が先手の玉へ接近するボーナスは先手玉の座標を
    // 使う。先手玉付近の後手駒で固定しないと、先手玉側の座標
    // 計算（% と / の取り違え）を検出できない。
    #[test]
    fn sente_king_coordinates_affect_proximity() {
        let sfen = "4k4/9/9/9/9/9/4g4/9/4K4 b - 1";
        let f = extract_features(&Board::from_sfen(sfen));
        assert_eq!(f[F_DEFENDER_PROXIMITY], -4);
        assert_eq!(evaluate(&Board::from_sfen(sfen)), -514);
    }

    // why: 玉の安全度は特徴量としても独立に立つ。符号や累積の
    // 取り違えは、合計値では駒の価値と混ざって見えにくい。
    #[test]
    fn king_safety_feature_stands_alone() {
        let f = extract_features(&Board::from_sfen("4k4/9/9/9/9/9/9/9/4KG3 b - 1"));
        assert_eq!(f[F_KING_SAFETY], 1);
    }

    // why: ベンチ局面の評価値を固定し、玉の座標計算や接近・安全度の
    // 境界が絡む書き換えを、合計値の段階でも検出できるようにする。
    // 値は検証済みの現行実装の出力である。
    #[test]
    fn evaluate_bench_positions_pinned() {
        assert_eq!(
            evaluate(&Board::from_sfen(
                "ln1gkgsnl/1r5b1/pp1pppppp/2p3P2/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL w - 1"
            )),
            591
        );
        // 玉が隅にいる局面では、玉の座標計算の取り違えが接近
        // ボーナスに直結する。
        assert_eq!(
            evaluate(&Board::from_sfen("8k/7G1/9/9/9/9/9/9/4K4 b - 1")),
            505
        );
    }
}
