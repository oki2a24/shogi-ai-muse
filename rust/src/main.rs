//! USIプロトコルの入出力（Rust版）。Python版 usi.py と同じコマンドに
//! 同じ規則で応答する。検証用に perft / eval コマンドも受け付ける。

use std::collections::HashMap;
use std::io::{BufRead, Write};

use shogi_ai_rs::board::{self, move_to_usi, Board, STARTPOS_SFEN};
use shogi_ai_rs::book;
use shogi_ai_rs::nnue::{v2_firing_counters, InferenceNet, Network};
use shogi_ai_rs::search::{
    difficulty_count, difficulty_level, Evaluator, LevelEvaluator, SearchInfo, Searcher, MATE_SCORE,
};

const DEFAULT_DEPTH: i32 = 30;

/// 指定された名前の重みファイルを探し、最初に見つかったパスを返す。
///
/// 探索順はカレントディレクトリ、実行ファイルの隣の順。
fn find_weights_file(filename: &str) -> Option<String> {
    if std::path::Path::new(filename).exists() {
        return Some(filename.to_string());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join(filename);
            if beside.exists() {
                return Some(beside.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// USIエンジンの状態とコマンド処理を持つ構造体。
struct Engine {
    board: Board,
    searcher: Searcher,
    /// 現在の Difficulty の段階（1〜段階表の行数）。
    ///
    /// usinewgame で探索器を作り直しても段階が戻らないよう、
    /// 探索器とは別に保持して再適用する。
    difficulty: i32,
    /// NNUE評価器の使い方の指定（環境変数 SHOGI_NNUE_MODE）。
    nnue_mode: NnueMode,
}

/// NNUE評価器の使い方の指定。
///
/// 既定（Auto）では Difficulty の段階定義が評価器を決める。
/// NNUE段階はその段階専用の重みファイル（nnue_weights_lv<N>.json）
/// が読み込めた場合に量子化NNUEになり、手作り評価の段階は
/// 重みファイルがあっても手作り評価のままである。過去の強さを
/// ファイルの移動なしにいつでも選べるようにするためである。
/// Quant / F32 / Off は計測用の上書きで、段階によらず
/// 量子化NNUE / f32 NNUE / 手作り評価を強制する。手作り評価の
/// 段階でNNUEを強制する場合は、重みの場所を環境変数
/// SHOGI_NNUE_WEIGHTS で明示する必要がある。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NnueMode {
    Auto,
    Quant,
    F32,
    Off,
}

/// 環境変数から NNUE の使い方を読む。
///
/// SHOGI_NNUE_MODE=quant|f32|off。未指定なら Auto。
fn nnue_mode_from_env() -> NnueMode {
    match std::env::var("SHOGI_NNUE_MODE").as_deref() {
        Ok("quant") => NnueMode::Quant,
        Ok("f32") => NnueMode::F32,
        Ok("off") => NnueMode::Off,
        _ => NnueMode::Auto,
    }
}

/// 使う評価器の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EvaluatorKind {
    Handcrafted,
    NnueF32,
    NnueQuant,
}

/// 段階の評価器定義・重みの有無・指定から、使う評価器の種類を決める。
fn select_evaluator(
    level_evaluator: LevelEvaluator,
    has_weights: bool,
    mode: NnueMode,
) -> EvaluatorKind {
    if !has_weights || mode == NnueMode::Off {
        return EvaluatorKind::Handcrafted;
    }
    match mode {
        NnueMode::Quant => EvaluatorKind::NnueQuant,
        NnueMode::F32 => EvaluatorKind::NnueF32,
        NnueMode::Auto => match level_evaluator {
            LevelEvaluator::QuantizedNnue(_) => EvaluatorKind::NnueQuant,
            LevelEvaluator::Handcrafted => EvaluatorKind::Handcrafted,
        },
        NnueMode::Off => EvaluatorKind::Handcrafted,
    }
}

impl Engine {
    /// 初期局面と探索器を用意する。
    ///
    /// 既定の段階は最終段階で、評価器は段階定義に従う
    /// （refresh_evaluator 参照）。環境変数 SHOGI_NNUE_MODE
    /// による上書きは計測用。
    fn new() -> Engine {
        let mut engine = Engine {
            board: Board::from_sfen(STARTPOS_SFEN),
            searcher: Searcher::default(),
            difficulty: difficulty_count(),
            nnue_mode: nnue_mode_from_env(),
        };
        engine.refresh_evaluator();
        engine
    }

    /// 現在の Difficulty に合わせて評価器を選び直す。
    ///
    /// NNUE段階では、その段階専用の重みファイルをカレント
    /// ディレクトリ、実行ファイルの隣の順に探す。環境変数
    /// SHOGI_NNUE_WEIGHTS があれば、段階によらずそのファイルを
    /// 重みとして使う（計測用の上書き）。重みが読み込めない
    /// 場合は手作り評価にフォールバックする。
    fn refresh_evaluator(&mut self) {
        let level_evaluator = difficulty_level(self.difficulty).evaluator;
        let path = match std::env::var("SHOGI_NNUE_WEIGHTS") {
            Ok(p) if std::path::Path::new(&p).exists() => Some(p),
            _ => match level_evaluator {
                LevelEvaluator::QuantizedNnue(name) => find_weights_file(name),
                LevelEvaluator::Handcrafted => None,
            },
        };
        let network = path.and_then(|p| Network::load(&p).ok());
        let kind = select_evaluator(level_evaluator, network.is_some(), self.nnue_mode);
        if let (Some(net), EvaluatorKind::NnueF32 | EvaluatorKind::NnueQuant) = (network, kind) {
            let mut infer = InferenceNet::from_network(&net);
            if kind == EvaluatorKind::NnueQuant {
                infer.enable_quantized_tail();
            }
            self.searcher
                .set_evaluator(Evaluator::Nnue(Box::new(infer)));
        } else {
            self.searcher.set_evaluator(Evaluator::Handcrafted);
        }
    }

    /// setoption コマンドを解釈し、Difficulty の段階を反映する。
    ///
    /// 対応するオプションは Difficulty のみで、それ以外は無視する。
    /// 形式: setoption name Difficulty value Lv3
    fn set_option(&mut self, tokens: &[&str]) {
        if tokens.len() >= 5
            && tokens[1] == "name"
            && tokens[2] == "Difficulty"
            && tokens[3] == "value"
        {
            if let Some(level) = tokens[4]
                .strip_prefix("Lv")
                .and_then(|n| n.parse::<i32>().ok())
            {
                self.difficulty = level.clamp(1, difficulty_count());
                self.searcher.apply_difficulty(self.difficulty);
                self.refresh_evaluator();
            }
        }
    }

    /// position コマンドを解釈し、局面と棋譜を反映する。
    fn set_position(&mut self, tokens: &[&str]) {
        let mut idx;
        if tokens[1] == "startpos" {
            self.board = Board::from_sfen(STARTPOS_SFEN);
            idx = 2;
        } else {
            let sfen = tokens[2..6].join(" ");
            self.board = Board::from_sfen(&sfen);
            idx = 6;
        }
        if idx < tokens.len() && tokens[idx] == "moves" {
            idx += 1;
            while idx < tokens.len() {
                let m = self.board.parse_usi_move(tokens[idx]);
                self.board.make_move(m);
                // 千日手判定のため、対局履歴の王手状態を確定させる。
                self.board.resolve_check_history();
                idx += 1;
            }
        }
    }

    /// go の引数から (最大深さ, 制限時間[秒], ノード上限) を決める。
    ///
    /// 時間の配分はPython版と同じ簡易規則。秒読みがある場合はその8割、
    /// 持ち時間制の場合は残り時間の15分の1と増加分の半分を使う。
    fn parse_go(&self, tokens: &[&str]) -> (i32, Option<f64>, Option<u64>) {
        let mut params: HashMap<&str, i64> = HashMap::new();
        let mut i = 1;
        while i < tokens.len() {
            let key = tokens[i];
            if matches!(
                key,
                "btime" | "wtime" | "byoyomi" | "binc" | "winc" | "movetime" | "depth" | "nodes"
            ) && i + 1 < tokens.len()
            {
                params.insert(key, tokens[i + 1].parse().unwrap_or(0));
                i += 2;
            } else {
                i += 1;
            }
        }
        if let Some(&depth) = params.get("depth") {
            return (depth as i32, None, None);
        }
        if let Some(&nodes) = params.get("nodes") {
            return (DEFAULT_DEPTH, None, Some(nodes as u64));
        }
        if let Some(&movetime) = params.get("movetime") {
            return (DEFAULT_DEPTH, Some(movetime as f64 / 1000.0 * 0.95), None);
        }
        if let Some(&byoyomi) = params.get("byoyomi") {
            if byoyomi != 0 {
                return (DEFAULT_DEPTH, Some(byoyomi as f64 / 1000.0 * 0.8), None);
            }
        }
        let remaining = if self.board.turn > 0 {
            "btime"
        } else {
            "wtime"
        };
        let inc = if self.board.turn > 0 { "binc" } else { "winc" };
        if let Some(&rest) = params.get(remaining) {
            let limit = rest as f64 / 1000.0 / 15.0
                + params.get(inc).copied().unwrap_or(0) as f64 / 1000.0 * 0.5;
            return (DEFAULT_DEPTH, Some(limit.clamp(0.05, 30.0)), None);
        }
        (4, None, None)
    }

    /// go コマンドを解釈して探索し、bestmove 行を返す。
    ///
    /// 定跡に載っている局面では、探索せずに定跡手を返す。
    /// 探索中は反復深化の各深さで info 行を out へ出す。
    fn go(&mut self, tokens: &[&str], out: &mut impl Write) -> String {
        // 入玉宣言可能な局面はその時点で勝ち。定跡・探索より優先し、
        // USIの決まりに従って bestmove win を返す。
        if self.board.can_declare_nyugyoku() {
            return "bestmove win".to_string();
        }
        if let Some(book_move) = book::lookup(&self.board) {
            return format!("bestmove {}", book_move);
        }
        let (max_depth, time_limit, node_limit) = self.parse_go(tokens);
        let start = std::time::Instant::now();
        let (m, _score) = self.searcher.search_bestmove_with_info(
            &mut self.board,
            max_depth,
            time_limit,
            node_limit,
            &mut |info| {
                let _ = writeln!(out, "{}", format_info(info, start.elapsed().as_millis()));
                let _ = out.flush();
            },
        );
        match m {
            None => "bestmove resign".to_string(),
            Some(m) => format!("bestmove {}", move_to_usi(m)),
        }
    }
}

/// 探索情報を USI の info 行に整形する。
///
/// 評価値は手番視点。詰み筋は score mate <手数> の形にし、
/// 詰まされる側は負の手数で表す（USI の慣習）。
fn format_info(info: &SearchInfo, elapsed_ms: u128) -> String {
    let score = if info.score.abs() > MATE_SCORE - 1000 {
        let plies = MATE_SCORE - info.score.abs();
        if info.score > 0 {
            format!("mate {}", plies)
        } else {
            format!("mate -{}", plies)
        }
    } else {
        format!("cp {}", info.score)
    };
    let pv: Vec<String> = info.pv.iter().map(|&m| move_to_usi(m)).collect();
    format!(
        "info depth {} nodes {} time {} score {} pv {}",
        info.depth,
        info.nodes,
        elapsed_ms,
        score,
        pv.join(" ")
    )
}

/// 標準入力からUSIコマンドを読み、応答を標準出力へ返す。
fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut engine = Engine::new();
    for line in stdin.lock().lines() {
        let line = line.unwrap_or_default();
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }
        match tokens[0] {
            "quit" => break,
            "usi" => {
                // ビルド識別子（git ハッシュ）を含め、どのビルドが
                // 動いているか判別できるようにする。
                writeln!(out, "id name shogi-ai-rs ({})", env!("SHOGI_BUILD_ID")).unwrap();
                writeln!(out, "id author Muse").unwrap();
                // 選択肢は段階表（DIFFICULTY_LEVELS）から生成する。
                // 段階が増えても、この行は変更しなくてよい。
                let vars: Vec<String> = (1..=difficulty_count())
                    .map(|lv| format!("Lv{}", lv))
                    .collect();
                writeln!(
                    out,
                    "option name Difficulty type combo default Lv{} var {}",
                    difficulty_count(),
                    vars.join(" var ")
                )
                .unwrap();
                writeln!(out, "usiok").unwrap();
            }
            "isready" => writeln!(out, "readyok").unwrap(),
            "usinewgame" => {
                let difficulty = engine.difficulty;
                engine = Engine::new();
                engine.difficulty = difficulty;
                engine.searcher.apply_difficulty(difficulty);
                engine.refresh_evaluator();
            }
            "setoption" => engine.set_option(&tokens),
            "position" => engine.set_position(&tokens),
            "go" => {
                let bestmove = engine.go(&tokens, &mut out);
                writeln!(out, "{}", bestmove).unwrap();
                // 発火証拠の監視用。環境変数 SHOGI_V2_COUNTERS が
                // 設定されている場合だけ、v2固有特徴の発火カウンタ
                // を標準エラーへ出す（USIの標準出力は汚さない）。
                if std::env::var_os("SHOGI_V2_COUNTERS").is_some() {
                    let c = v2_firing_counters();
                    eprintln!(
                        "v2_counters stm={} hand_over_cap={} forbidden={}",
                        c.stm, c.hand_over_cap, c.forbidden
                    );
                }
            }
            "d" => writeln!(out, "{}", engine.board.to_sfen()).unwrap(),
            "perft" if tokens.len() >= 2 => {
                let depth: u32 = tokens[1].parse().unwrap_or(0);
                let mut board = engine.board.clone();
                writeln!(out, "perft {}", board::perft(&mut board, depth)).unwrap();
            }
            // 現在の段階の評価器による静的評価（先手視点）。
            "eval" => writeln!(
                out,
                "eval {}",
                engine.searcher.static_evaluate(&engine.board)
            )
            .unwrap(),
            _ => {}
        }
        out.flush().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // why: Difficulty の目的は過去の強さをいつでも選べることであり、
    // 重みファイルの有無で手作り評価の段階の評価器が変わっては
    // ならない。NNUE段階は重みが読み込めた場合にのみ量子化NNUEに
    // なり、なければ手作り評価に落ちる。計測用の上書き
    // （quant/f32/off）は段階によらず効く。
    #[test]
    fn evaluator_selection_follows_level() {
        let hand = LevelEvaluator::Handcrafted;
        let nnue = LevelEvaluator::QuantizedNnue("nnue_weights_lv6.json");
        // 既定（Auto）: 手作り評価の段階は重みがあっても手作り評価。
        assert_eq!(
            select_evaluator(hand, true, NnueMode::Auto),
            EvaluatorKind::Handcrafted
        );
        // NNUE段階は重みがあれば量子化NNUE、なければ手作り評価。
        assert_eq!(
            select_evaluator(nnue, true, NnueMode::Auto),
            EvaluatorKind::NnueQuant
        );
        assert_eq!(
            select_evaluator(nnue, false, NnueMode::Auto),
            EvaluatorKind::Handcrafted
        );
        // 上書き: 段階によらず強制できる。
        assert_eq!(
            select_evaluator(hand, true, NnueMode::Quant),
            EvaluatorKind::NnueQuant
        );
        assert_eq!(
            select_evaluator(nnue, true, NnueMode::F32),
            EvaluatorKind::NnueF32
        );
        assert_eq!(
            select_evaluator(nnue, true, NnueMode::Off),
            EvaluatorKind::Handcrafted
        );
        // 重みがなければ上書きでもNNUEにはならない。
        assert_eq!(
            select_evaluator(hand, false, NnueMode::Quant),
            EvaluatorKind::Handcrafted
        );
    }

    // why: 入玉宣言は USI では bestmove win で伝える決まりであり、
    // 宣言可能な局面で通常の指し手や投了を返すと勝ちを逃すため。
    #[test]
    fn go_declares_nyugyoku_win() {
        let mut engine = Engine::new();
        engine.set_position(&[
            "position",
            "sfen",
            "1R2K2R1/1B5B1/GGGGGGGGG/9/9/9/9/9/4k4",
            "b",
            "-",
            "1",
        ]);
        let mut out: Vec<u8> = Vec::new();
        assert_eq!(
            engine.go(&["go", "nodes", "1000"], &mut out),
            "bestmove win"
        );
    }

    // why: info 行は GUI と計測道具が解釈する外部形式であり、
    // 通常スコアは cp、詰み筋は mate <手数>（詰まされる側は負）
    // という USI の慣習を固定する。
    #[test]
    fn format_info_follows_usi_convention() {
        let board = Board::from_sfen(STARTPOS_SFEN);
        let m = board.parse_usi_move("7g7f");
        let info = SearchInfo {
            depth: 12,
            nodes: 54321,
            score: 135,
            pv: vec![m],
        };
        assert_eq!(
            format_info(&info, 250),
            "info depth 12 nodes 54321 time 250 score cp 135 pv 7g7f"
        );
        let mate = SearchInfo {
            score: MATE_SCORE - 5,
            ..info
        };
        assert!(format_info(&mate, 0).contains("score mate 5"));
        let mated = SearchInfo {
            score: -MATE_SCORE + 4,
            ..mate
        };
        assert!(format_info(&mated, 0).contains("score mate -4"));
    }
}
