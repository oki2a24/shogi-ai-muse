//! NNUE学習用の教師データを生成するツール（Rust版）。
//!
//! selfplay: 現行エンジン（手作り評価＋現在の探索）同士を対局させ、
//! 各局面について「局面（SFEN）、探索評価値（先手視点）、最終結果
//! （先手視点で勝ち1・引き分け0.5・負け0）」を記録する。序盤は
//! ランダムな手で多様化し、対局中も一定確率でランダムな手を混ぜる。
//!
//! augment: 既存局面から駒を1枚取り除く（または持ち駒に移す）
//! 変形局面を作り、教師エンジンの探索評価値でラベル付けする。
//! 自己対局だけでは駒構成が偏り、駒の価値が学習できない問題への
//! 対策。変形局面の result には探索評価値の勝率換算値を入れ、
//! 学習目標が探索評価値そのものになるようにする。
//!
//! 使い方:
//!   gen selfplay --games 300 --nodes 3000 --seed 1 --out base.jsonl \
//!       [--weights nnue_weights.json] [--f32]
//!   gen augment --data base.jsonl --variants 3 --nodes 3000 \
//!       --seed 2 --out augmented.jsonl [--weights ...] [--f32]
//!
//! --weights を与えると NNUE 評価器で対局・ラベル付けする
//! （既定は尾部量子化＝Lv6 相当、--f32 で f32 推論）。

use std::io::Write;

use shogi_ai_rs::board::{demote_to, hand_index, Board, KING, SENTE, STARTPOS_SFEN};
use shogi_ai_rs::nnue::Rng;
use shogi_ai_rs::search::{Searcher, MATE_SCORE};

/// 引数から --キー 値 の値を取り出す。
fn arg(args: &[String], key: &str, default: &str) -> String {
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == key {
            return args[i + 1].clone();
        }
        i += 1;
    }
    default.to_string()
}

/// シグモイド関数。
fn sigmoid(x: f64) -> f64 {
    if x < -60.0 {
        0.0
    } else if x > 60.0 {
        1.0
    } else {
        1.0 / (1.0 + (-x).exp())
    }
}

/// JSONLの1行から "sfen" の値を取り出す（SFENに引用符は含まれない）。
fn extract_sfen(line: &str) -> Option<String> {
    let key = "\"sfen\": \"";
    let start = line.find(key)? + key.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

/// 引数から教師の重み指定を取り出す。--weights が無ければ None。
/// 量子化が既定で、--f32 があれば f32 推論になる。
fn teacher_weights(args: &[String]) -> Option<(String, bool)> {
    let weights = arg(args, "--weights", "");
    if weights.is_empty() {
        None
    } else {
        Some((weights, !args.iter().any(|a| a == "--f32")))
    }
}

/// 探索器に教師の重みを反映する（指定が無ければ手作り評価のまま）。
fn apply_teacher(searcher: &mut Searcher, teacher: &Option<(String, bool)>) {
    if let Some((path, quantized_tail)) = teacher {
        searcher
            .load_nnue(path, *quantized_tail)
            .expect("NNUE重みの読み込みに失敗しました");
    }
}

/// 1局指し、(記録候補, 先手視点の結果) を返す。
///
/// 記録候補は (SFEN, 先手視点の探索評価値) の組。Python版
/// generate_data.py と同じ記録規則に従う。
fn play_game(
    rng: &mut Rng,
    nodes: u64,
    teacher: &Option<(String, bool)>,
) -> (Vec<(String, i32)>, f64) {
    let mut board = Board::from_sfen(STARTPOS_SFEN);
    let mut searcher = Searcher::default();
    apply_teacher(&mut searcher, teacher);
    let mut records = Vec::new();
    let mut seen: Vec<(String, u32)> = Vec::new();
    for _ in 0..6 {
        let legal = board.legal_moves();
        if legal.is_empty() {
            break;
        }
        let m = legal[rng.below(legal.len())];
        board.make_move(m);
        // 千日手判定のため、対局履歴の王手状態を確定させる。
        board.resolve_check_history();
    }
    let mut result = 0.5;
    for ply in 0..200 {
        let legal = board.legal_moves();
        if legal.is_empty() {
            result = if board.turn == SENTE { 0.0 } else { 1.0 };
            break;
        }
        let (bestmove, score) = searcher.search_bestmove(&mut board, 30, None, Some(nodes));
        let Some(mut bestmove) = bestmove else {
            // 手なしは詰み（負け）と入玉宣言（勝ち）の両方があるため、
            // スコアの符号で勝敗を決める。
            let turn_wins = score > 0;
            result = if (board.turn == SENTE) == turn_wins {
                1.0
            } else {
                0.0
            };
            break;
        };
        if score < -MATE_SCORE + 1000 {
            result = if board.turn == SENTE { 0.0 } else { 1.0 };
            break;
        }
        if ply >= 40 && score.abs() > 2500 {
            result = if score * board.turn as i32 > 0 {
                1.0
            } else {
                0.0
            };
            break;
        }
        if ply >= 2 && !board.in_check(board.turn) && score.abs() < MATE_SCORE - 1000 {
            records.push((board.to_sfen(), score * board.turn as i32));
        }
        if rng.below(100) < 8 {
            bestmove = legal[rng.below(legal.len())];
        }
        board.make_move(bestmove);
        let sfen = board.to_sfen();
        let key = sfen
            .rsplit_once(' ')
            .map(|(h, _)| h.to_string())
            .unwrap_or(sfen);
        let entry = seen.iter_mut().find(|(k, _)| *k == key);
        match entry {
            Some((_, count)) => {
                *count += 1;
                if *count >= 4 {
                    break;
                }
            }
            None => seen.push((key, 1)),
        }
    }
    (records, result)
}

/// 自己対局で教師データを生成する。
fn run_selfplay(args: &[String]) {
    let games: usize = arg(args, "--games", "100").parse().unwrap();
    let nodes: u64 = arg(args, "--nodes", "3000").parse().unwrap();
    let seed: u64 = arg(args, "--seed", "1").parse().unwrap();
    let out_path = arg(args, "--out", "base.jsonl");
    let teacher = teacher_weights(args);
    let mut rng = Rng::new(seed);
    let mut file = std::fs::File::create(&out_path).unwrap();
    let mut total = 0usize;
    for game in 0..games {
        let (records, result) = play_game(&mut rng, nodes, &teacher);
        for (sfen, score) in &records {
            writeln!(
                file,
                "{{\"sfen\": \"{sfen}\", \"score\": {score}, \"result\": {result}}}"
            )
            .unwrap();
            total += 1;
        }
        if (game + 1) % 20 == 0 || game + 1 == games {
            println!("selfplay {}/{} games, {} positions", game + 1, games, total);
        }
    }
    println!("done: {total} positions -> {out_path}");
}

/// 盤上の駒を1枚取り除くか持ち駒に移した変形局面を返す。
///
/// 変形できない場合（駒がない等）は None を返す。手番側に王手が
/// かかっている局面と、手番側が相手の玉に王手をかけている局面
/// （非合法な配置）は対象外とする。
fn make_variant(board: &Board, rng: &mut Rng) -> Option<Board> {
    let candidates: Vec<usize> = board
        .squares
        .iter()
        .enumerate()
        .filter(|(_, &p)| p != 0 && p.abs() != KING)
        .map(|(sq, _)| sq)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let sq = candidates[rng.below(candidates.len())];
    let piece = board.squares[sq];
    let owner = if piece > 0 { SENTE } else { -SENTE };
    let mut variant = board.clone();
    variant.squares[sq] = 0;
    if rng.below(2) == 0 {
        let demoted = demote_to(piece.abs());
        let base_type = if demoted != 0 { demoted } else { piece.abs() };
        let owner_idx = if owner == SENTE { 0 } else { 1 };
        variant.hands[owner_idx][hand_index(base_type) as usize] += 1;
    }
    let variant = Board::from_sfen(&variant.to_sfen());
    if variant.in_check(variant.turn) || variant.in_check(-variant.turn) {
        return None;
    }
    Some(variant)
}

/// 変形局面を生成して教師ラベルを付ける。
fn run_augment(args: &[String]) {
    let data_path = arg(args, "--data", "base.jsonl");
    let variants_per: usize = arg(args, "--variants", "3").parse().unwrap();
    let nodes: u64 = arg(args, "--nodes", "3000").parse().unwrap();
    let seed: u64 = arg(args, "--seed", "2").parse().unwrap();
    let out_path = arg(args, "--out", "augmented.jsonl");
    let mut rng = Rng::new(seed);
    let mut searcher = Searcher::default();
    apply_teacher(&mut searcher, &teacher_weights(args));
    let text = std::fs::read_to_string(&data_path).unwrap();
    let sources: Vec<String> = text.lines().filter_map(extract_sfen).collect();
    let mut file = std::fs::File::create(&out_path).unwrap();
    let mut total = 0usize;
    for (i, sfen) in sources.iter().enumerate() {
        let board = Board::from_sfen(sfen);
        for _ in 0..variants_per {
            let Some(mut variant) = make_variant(&board, &mut rng) else {
                continue;
            };
            let (bestmove, score) = searcher.search_bestmove(&mut variant, 30, None, Some(nodes));
            if bestmove.is_none() || score.abs() >= MATE_SCORE - 1000 {
                continue;
            }
            let sente_score = score * variant.turn as i32;
            let result = sigmoid(sente_score as f64 / 400.0);
            writeln!(
                file,
                "{{\"sfen\": \"{}\", \"score\": {sente_score}, \"result\": {result:.6}}}",
                variant.to_sfen()
            )
            .unwrap();
            total += 1;
        }
        if (i + 1) % 500 == 0 {
            println!(
                "augment {}/{} sources, {} variants",
                i + 1,
                sources.len(),
                total
            );
        }
    }
    println!("done: {total} variants -> {out_path}");
}

/// エントリポイント。モード（selfplay / augment）を読み分ける。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("selfplay") => run_selfplay(&args),
        Some("augment") => run_augment(&args),
        _ => {
            eprintln!("使い方: gen selfplay|augment [オプション]");
            std::process::exit(1);
        }
    }
}
