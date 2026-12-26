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
//!   gen selfplay --teacher-level 23 --games 300 --nodes 3000 --seed 1 \
//!       --out base.jsonl [--weights nnue_weights.json] [--f32]
//!   gen augment --teacher-level 23 --data base.jsonl --variants 3 \
//!       --nodes 3000 --seed 2 --out augmented.jsonl [--weights ...] [--f32]
//!
//! --teacher-level は必須。教師の探索構成を段階で明示し、
//! Searcher::default() の「その時点の最強」への暗黙追従で教師世代が
//! ずれる事故を防ぐ（EXP-0069）。NNUE段階では --weights も必須で、
//! 重み未指定のまま手作り評価へ沈黙フォールバックしない。
//! --weights を与えると NNUE 評価器で対局・ラベル付けする
//! （既定は尾部量子化、--f32 で f32 推論）。
//!
//! 記録行は既存形式（sfen/score/result）を保ち、最善手属性
//! （best_capture/best_promote/best_drop/best_check）と記録時の
//! 王手フラグ（in_check）を追加フィールドとして持つ。シャード単位の
//! カウンタと由来は `<out>.meta.json` へ書く。

use std::io::Write;

use shogi_ai_rs::board::{
    demote_to, hand_index, move_is_drop, move_is_promotion, move_to_sq, Board, KING, SENTE,
    STARTPOS_SFEN,
};
use shogi_ai_rs::nnue::Rng;
use shogi_ai_rs::search::{
    difficulty_count, difficulty_level, LevelEvaluator, Searcher, MATE_SCORE,
};

/// quiet Q2 のスコア閾値（EXP-0069で固定）。|score| がこれを
/// 超える局面を Q2 選別で除外する。
const QUIET_Q2_SCORE_LIMIT: i32 = 2000;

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

/// 引数から教師レベルを取り出す。--teacher-level は必須で、
/// 欠落・範囲外はエラーにする（暗黙追従のまま生成を始めない）。
fn parse_teacher_level(args: &[String]) -> Result<i32, String> {
    let raw = arg(args, "--teacher-level", "");
    if raw.is_empty() {
        return Err(
            "--teacher-level が必須です（教師世代の暗黙追従を防ぐため、EXP-0069）".to_string(),
        );
    }
    let level: i32 = raw
        .parse()
        .map_err(|_| format!("--teacher-level が整数でない: {raw}"))?;
    if !(1..=difficulty_count()).contains(&level) {
        return Err(format!(
            "--teacher-level が範囲外: {level}（1..={}）",
            difficulty_count()
        ));
    }
    Ok(level)
}

/// 教師レベルと重み指定の組み合わせを検査する。NNUE段階では
/// 重み指定が必須で、未指定のまま手作り評価へ落ちる生成を弾く。
fn validate_teacher(level: i32, teacher: &Option<(String, bool)>) -> Result<(), String> {
    if matches!(
        difficulty_level(level).evaluator,
        LevelEvaluator::QuantizedNnue(_)
    ) && teacher.is_none()
    {
        return Err(format!(
            "教師レベル{level}はNNUE段階のため --weights が必須です"
        ));
    }
    Ok(())
}

/// 教師レベルと重み指定を引数から確定する。問題があれば
/// エラーメッセージを出して終了する。
fn teacher_config(args: &[String]) -> (i32, Option<(String, bool)>) {
    let level = parse_teacher_level(args).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let teacher = teacher_weights(args);
    if let Err(e) = validate_teacher(level, &teacher) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    (level, teacher)
}

/// 教師の最善手の属性（quiet選別と発火証拠の材料、EXP-0069）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BestMoveAttrs {
    /// 取る手かどうか。
    capture: bool,
    /// 成る手かどうか。
    promote: bool,
    /// 持ち駒を打つ手かどうか。
    drop: bool,
    /// 着手後に相手へ王手がかかるかどうか。
    check: bool,
}

/// 局面と最善手から属性を判定する。王手判定は着手後の盤面で
/// 相手（着手後の手番）が王手されているかを見る。
fn best_move_attrs(board: &Board, m: u16) -> BestMoveAttrs {
    let mut after = board.clone();
    after.make_move(m);
    BestMoveAttrs {
        capture: board.squares[move_to_sq(m)] != 0,
        promote: move_is_promotion(m),
        drop: move_is_drop(m),
        check: after.in_check(after.turn),
    }
}

/// 記録候補1件（局面・先手視点スコア・最善手属性・王手フラグ）。
struct Record {
    /// 局面のSFEN。
    sfen: String,
    /// 先手視点の探索評価値。
    score: i32,
    /// 教師の最善手の属性。
    attrs: BestMoveAttrs,
    /// 記録時に手番側が王手されていたか（記録規則により常時false
    /// のはずで、その確認自体が発火証拠になる）。
    in_check: bool,
}

/// 記録1件をJSONLの1行にする。既存形式（sfen/score/result）を
/// 先頭に保ち、属性は追加フィールドとして後ろに置く。学習器は
/// 追加フィールドを無視するため旧コーパスと互換である。
fn format_record(record: &Record, result: f64) -> String {
    format!(
        "{{\"sfen\": \"{}\", \"score\": {}, \"result\": {}, \"best_capture\": {}, \"best_promote\": {}, \"best_drop\": {}, \"best_check\": {}, \"in_check\": {}}}",
        record.sfen,
        record.score,
        result,
        record.attrs.capture,
        record.attrs.promote,
        record.attrs.drop,
        record.attrs.check,
        record.in_check,
    )
}

/// 1局分の生成カウンタ（シャード集計の材料）。
#[derive(Clone, Copy, Default)]
struct GameStats {
    /// 指した手数（序盤ランダム手を含む）。
    plies: usize,
    /// 8%ランダム手が発火して最善手を置き換えた回数。
    random_moves: usize,
    /// スコア裁定（ply≥40かつ|score|>2500）で打ち切ったかどうか。
    adjudicated: bool,
}

/// シャード単位のカウンタ（EXP-0069）。生成の発火証拠と
/// quiet保持率の実測に使う。
#[derive(Clone, Copy, Default)]
struct ShardStats {
    /// 対局数。
    games: usize,
    /// 記録局面数。
    records: usize,
    /// quiet Q1（取る手・王手を除外）で保持される局面数。
    q1_kept: usize,
    /// quiet Q2（|score|>2000を除外）で保持される局面数。
    q2_kept: usize,
    /// 8%ランダム手の発火回数。
    random_moves: usize,
    /// スコア裁定で打ち切った対局数。
    adjudicated: usize,
    /// 総手数（平均手数の材料）。
    total_plies: usize,
    /// 先手勝ちの対局数。
    sente_wins: usize,
    /// 引き分けの対局数。
    draws: usize,
    /// 後手勝ちの対局数。
    gote_wins: usize,
    /// 最善手が取る手だった記録数。
    best_capture: usize,
    /// 最善手が成る手だった記録数。
    best_promote: usize,
    /// 最善手が打ち駒だった記録数。
    best_drop: usize,
    /// 最善手が王手だった記録数。
    best_check: usize,
    /// 王手中局面を記録した数（禁止ケース、0であること）。
    in_check_records: usize,
}

impl ShardStats {
    /// 記録1件を数える。Q1は取る手・王手を除外し成りは残す。
    /// Q2は |score| が閾値を超える局面を除外する。
    fn observe_record(&mut self, score: i32, attrs: &BestMoveAttrs, in_check: bool) {
        self.records += 1;
        if !attrs.capture && !attrs.check {
            self.q1_kept += 1;
        }
        if score.abs() <= QUIET_Q2_SCORE_LIMIT {
            self.q2_kept += 1;
        }
        self.best_capture += attrs.capture as usize;
        self.best_promote += attrs.promote as usize;
        self.best_drop += attrs.drop as usize;
        self.best_check += attrs.check as usize;
        self.in_check_records += in_check as usize;
    }

    /// 対局1局の結果を数える。
    fn observe_game(&mut self, result: f64, plies: usize, random_moves: usize, adjudicated: bool) {
        self.games += 1;
        self.total_plies += plies;
        self.random_moves += random_moves;
        self.adjudicated += adjudicated as usize;
        if result == 1.0 {
            self.sente_wins += 1;
        } else if result == 0.0 {
            self.gote_wins += 1;
        } else {
            self.draws += 1;
        }
    }

    /// quiet Q1 の保持率（記録ゼロなら0）。
    fn q1_rate(&self) -> f64 {
        if self.records == 0 {
            0.0
        } else {
            self.q1_kept as f64 / self.records as f64
        }
    }

    /// quiet Q2 の保持率（記録ゼロなら0）。
    fn q2_rate(&self) -> f64 {
        if self.records == 0 {
            0.0
        } else {
            self.q2_kept as f64 / self.records as f64
        }
    }

    /// 平均手数（対局ゼロなら0）。
    fn avg_plies(&self) -> f64 {
        if self.games == 0 {
            0.0
        } else {
            self.total_plies as f64 / self.games as f64
        }
    }
}

/// JSON文字列として安全な形にエスケープする（パス用）。
fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// シャードの由来とカウンタを `<out>.meta.json` へ書く。
#[allow(clippy::too_many_arguments)]
fn write_meta(
    out_path: &str,
    mode: &str,
    teacher_level: i32,
    teacher: &Option<(String, bool)>,
    nodes: u64,
    seed: u64,
    stats: &ShardStats,
) {
    let (weights, quantized) = match teacher {
        Some((path, quantized_tail)) => (format!("\"{}\"", json_escape(path)), *quantized_tail),
        None => ("null".to_string(), false),
    };
    let meta = format!(
        "{{\"mode\": \"{mode}\", \"teacher_level\": {teacher_level}, \"weights\": {weights}, \"quantized_tail\": {quantized}, \"nodes\": {nodes}, \"seed\": {seed}, \"games\": {}, \"records\": {}, \"q1_kept\": {}, \"q1_rate\": {:.6}, \"q2_kept\": {}, \"q2_rate\": {:.6}, \"random_moves\": {}, \"adjudicated\": {}, \"avg_plies\": {:.3}, \"sente_wins\": {}, \"draws\": {}, \"gote_wins\": {}, \"best_capture\": {}, \"best_promote\": {}, \"best_drop\": {}, \"best_check\": {}, \"in_check_records\": {}}}\n",
        stats.games,
        stats.records,
        stats.q1_kept,
        stats.q1_rate(),
        stats.q2_kept,
        stats.q2_rate(),
        stats.random_moves,
        stats.adjudicated,
        stats.avg_plies(),
        stats.sente_wins,
        stats.draws,
        stats.gote_wins,
        stats.best_capture,
        stats.best_promote,
        stats.best_drop,
        stats.best_check,
        stats.in_check_records,
    );
    std::fs::write(format!("{out_path}.meta.json"), meta).unwrap();
}

/// 1局指し、(記録候補, 先手視点の結果, 対局カウンタ) を返す。
///
/// 記録候補は局面・先手視点の探索評価値・最善手属性の組。Python版
/// generate_data.py と同じ記録規則に従う。教師の探索構成は
/// teacher_level で明示し、暗黙追従しない（EXP-0069）。
fn play_game(
    rng: &mut Rng,
    nodes: u64,
    teacher_level: i32,
    teacher: &Option<(String, bool)>,
) -> (Vec<Record>, f64, GameStats) {
    let mut board = Board::from_sfen(STARTPOS_SFEN);
    let mut searcher = Searcher::default();
    searcher.apply_difficulty(teacher_level);
    apply_teacher(&mut searcher, teacher);
    let mut records = Vec::new();
    let mut seen: Vec<(String, u32)> = Vec::new();
    let mut game_stats = GameStats::default();
    for _ in 0..6 {
        let legal = board.legal_moves();
        if legal.is_empty() {
            break;
        }
        let m = legal[rng.below(legal.len())];
        board.make_move(m);
        game_stats.plies += 1;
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
            game_stats.adjudicated = true;
            result = if score * board.turn as i32 > 0 {
                1.0
            } else {
                0.0
            };
            break;
        }
        if ply >= 2 && !board.in_check(board.turn) && score.abs() < MATE_SCORE - 1000 {
            records.push(Record {
                sfen: board.to_sfen(),
                score: score * board.turn as i32,
                attrs: best_move_attrs(&board, bestmove),
                in_check: board.in_check(board.turn),
            });
        }
        if rng.below(100) < 8 {
            bestmove = legal[rng.below(legal.len())];
            game_stats.random_moves += 1;
        }
        board.make_move(bestmove);
        game_stats.plies += 1;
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
    (records, result, game_stats)
}

/// 自己対局で教師データを生成する。
fn run_selfplay(args: &[String]) {
    let games: usize = arg(args, "--games", "100").parse().unwrap();
    let nodes: u64 = arg(args, "--nodes", "3000").parse().unwrap();
    let seed: u64 = arg(args, "--seed", "1").parse().unwrap();
    let out_path = arg(args, "--out", "base.jsonl");
    let (teacher_level, teacher) = teacher_config(args);
    let mut rng = Rng::new(seed);
    let mut file = std::fs::File::create(&out_path).unwrap();
    let mut stats = ShardStats::default();
    for game in 0..games {
        let (records, result, game_stats) = play_game(&mut rng, nodes, teacher_level, &teacher);
        for record in &records {
            writeln!(file, "{}", format_record(record, result)).unwrap();
            stats.observe_record(record.score, &record.attrs, record.in_check);
        }
        stats.observe_game(
            result,
            game_stats.plies,
            game_stats.random_moves,
            game_stats.adjudicated,
        );
        if (game + 1) % 20 == 0 || game + 1 == games {
            println!(
                "selfplay {}/{} games, {} positions",
                game + 1,
                games,
                stats.records
            );
        }
    }
    write_meta(
        &out_path,
        "selfplay",
        teacher_level,
        &teacher,
        nodes,
        seed,
        &stats,
    );
    println!(
        "done: {} positions -> {out_path} (q1_rate {:.4}, q2_rate {:.4}, random {}, adjudicated {}, in_check_records {})",
        stats.records,
        stats.q1_rate(),
        stats.q2_rate(),
        stats.random_moves,
        stats.adjudicated,
        stats.in_check_records,
    );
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
    let (teacher_level, teacher) = teacher_config(args);
    let mut rng = Rng::new(seed);
    let mut searcher = Searcher::default();
    searcher.apply_difficulty(teacher_level);
    apply_teacher(&mut searcher, &teacher);
    let text = std::fs::read_to_string(&data_path).unwrap();
    let sources: Vec<String> = text.lines().filter_map(extract_sfen).collect();
    let mut file = std::fs::File::create(&out_path).unwrap();
    let mut stats = ShardStats::default();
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
            let record = Record {
                sfen: variant.to_sfen(),
                score: sente_score,
                attrs: best_move_attrs(&variant, bestmove.unwrap()),
                in_check: variant.in_check(variant.turn),
            };
            // augment の result は勝率換算値（selfplay の実勝敗とは
            // 意味が違う。学習器側の適合検査が由来を判別する）。
            let line = format_record(&record, result);
            writeln!(file, "{line}").unwrap();
            stats.observe_record(record.score, &record.attrs, record.in_check);
        }
        if (i + 1) % 500 == 0 {
            println!(
                "augment {}/{} sources, {} variants",
                i + 1,
                sources.len(),
                stats.records
            );
        }
    }
    write_meta(
        &out_path,
        "augment",
        teacher_level,
        &teacher,
        nodes,
        seed,
        &stats,
    );
    println!("done: {} variants -> {out_path}", stats.records);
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

#[cfg(test)]
mod tests {
    use super::*;
    use shogi_ai_rs::board::move_to_usi;
    use shogi_ai_rs::search::difficulty_count;

    /// USI表記で合法手を1つ引く（テスト用）。
    fn legal_by_usi(board: &Board, usi: &str) -> u16 {
        board
            .clone()
            .legal_moves()
            .into_iter()
            .find(|&m| move_to_usi(m) == usi)
            .unwrap_or_else(|| panic!("合法手に {usi} がない"))
    }

    #[test]
    fn 最善手属性は取る手と成りと打ち駒と王手を区別する() {
        // why: quiet Q1（取る手＋王手の除外）と属性内訳の発火証拠は、
        // 属性判定が実局面で正しく分かれることが前提になるため。
        let board = Board::from_sfen("4k4/9/4p4/4P4/9/9/9/9/4K4 b - 1");
        let attrs = best_move_attrs(&board, legal_by_usi(&board, "5d5c"));
        assert!(attrs.capture && !attrs.promote && !attrs.drop && !attrs.check);

        let board = Board::from_sfen("4k4/9/6P2/9/9/9/9/9/4K4 b - 1");
        let attrs = best_move_attrs(&board, legal_by_usi(&board, "3c3b+"));
        assert!(!attrs.capture && attrs.promote && !attrs.drop && !attrs.check);

        let board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1");
        let attrs = best_move_attrs(&board, legal_by_usi(&board, "G*5b"));
        assert!(!attrs.capture && !attrs.promote && attrs.drop && attrs.check);

        let board = Board::from_sfen(STARTPOS_SFEN);
        let attrs = best_move_attrs(&board, legal_by_usi(&board, "7g7f"));
        assert!(!attrs.capture && !attrs.promote && !attrs.drop && !attrs.check);
    }

    #[test]
    fn 記録行は既存形式を保ち属性を追加フィールドで持つ() {
        // why: 学習器は sfen/score/result を部分文字列で読むため、
        // 追加フィールドは既存3項目の後ろに置き、旧形式の読み取りを
        // 壊さないことを固定する。
        let record = Record {
            sfen: STARTPOS_SFEN.to_string(),
            score: 13,
            attrs: BestMoveAttrs {
                capture: true,
                promote: false,
                drop: false,
                check: true,
            },
            in_check: false,
        };
        let line = format_record(&record, 1.0);
        assert!(line.starts_with(&format!(
            "{{\"sfen\": \"{STARTPOS_SFEN}\", \"score\": 13, \"result\": 1"
        )));
        assert!(line.contains("\"best_capture\": true"));
        assert!(line.contains("\"best_promote\": false"));
        assert!(line.contains("\"best_drop\": false"));
        assert!(line.contains("\"best_check\": true"));
        assert!(line.contains("\"in_check\": false"));
        assert_eq!(extract_sfen(&line).as_deref(), Some(STARTPOS_SFEN));
    }

    #[test]
    fn シャードカウンタはq1q2保持率と内訳を数える() {
        // why: Q1は取る手・王手を除外し成りは残す、Q2は |score|>2000
        // を除外する、という宣言の定義をカウンタ側で固定するため。
        let quiet = BestMoveAttrs::default();
        let capture = BestMoveAttrs {
            capture: true,
            ..Default::default()
        };
        let check = BestMoveAttrs {
            check: true,
            ..Default::default()
        };
        let promote = BestMoveAttrs {
            promote: true,
            ..Default::default()
        };
        let mut stats = ShardStats::default();
        stats.observe_record(100, &quiet, false);
        stats.observe_record(2000, &promote, false);
        stats.observe_record(2001, &quiet, false);
        stats.observe_record(-2000, &capture, false);
        stats.observe_record(0, &check, true);
        assert_eq!(stats.records, 5);
        assert_eq!(stats.q1_kept, 3);
        assert_eq!(stats.q2_kept, 4);
        assert!((stats.q1_rate() - 0.6).abs() < 1e-12);
        assert!((stats.q2_rate() - 0.8).abs() < 1e-12);
        assert_eq!(stats.best_capture, 1);
        assert_eq!(stats.best_promote, 1);
        assert_eq!(stats.best_check, 1);
        assert_eq!(stats.in_check_records, 1);

        stats.observe_game(1.0, 90, 7, true);
        stats.observe_game(0.5, 110, 9, false);
        stats.observe_game(0.0, 80, 5, false);
        assert_eq!(stats.games, 3);
        assert_eq!(stats.sente_wins, 1);
        assert_eq!(stats.draws, 1);
        assert_eq!(stats.gote_wins, 1);
        assert_eq!(stats.random_moves, 21);
        assert_eq!(stats.adjudicated, 1);
        assert!((stats.avg_plies() - 280.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn 教師レベルは明示指定が必須で範囲外を弾く() {
        // why: Searcher::default() の暗黙追従で教師世代が知らない
        // うちにずれる事故を防ぐことが、明示化の目的であるため。
        let none: Vec<String> = vec!["gen".into(), "selfplay".into()];
        assert!(parse_teacher_level(&none).is_err());
        let zero: Vec<String> = vec![
            "gen".into(),
            "selfplay".into(),
            "--teacher-level".into(),
            "0".into(),
        ];
        assert!(parse_teacher_level(&zero).is_err());
        let over: Vec<String> = vec![
            "gen".into(),
            "selfplay".into(),
            "--teacher-level".into(),
            (difficulty_count() + 1).to_string(),
        ];
        assert!(parse_teacher_level(&over).is_err());
        let ok: Vec<String> = vec![
            "gen".into(),
            "selfplay".into(),
            "--teacher-level".into(),
            difficulty_count().to_string(),
        ];
        assert_eq!(parse_teacher_level(&ok), Ok(difficulty_count()));
    }

    #[test]
    fn nnue段階の教師は重み指定なしでは生成を始めない() {
        // why: 重み未指定のまま手作り評価で生成すると、教師世代を
        // 明示したつもりで評価器だけ別物になる沈黙のフォールバックを
        // 防ぐため。
        assert!(validate_teacher(difficulty_count(), &None).is_err());
        let weights = Some(("weights/nnue_weights_lv23.json".to_string(), false));
        assert!(validate_teacher(difficulty_count(), &weights).is_ok());
        assert!(validate_teacher(1, &None).is_ok());
    }
}
