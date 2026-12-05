//! USIプロトコルの入出力（Rust版）。Python版 usi.py と同じコマンドに
//! 同じ規則で応答する。検証用に perft / eval コマンドも受け付ける。

use std::collections::HashMap;
use std::io::{BufRead, Write};

use shogi_ai_rs::board::{self, move_to_usi, Board, STARTPOS_SFEN};
use shogi_ai_rs::nnue::{InferenceNet, Network};
use shogi_ai_rs::search::{difficulty_count, Evaluator, Searcher};
use shogi_ai_rs::{book, evaluate};

const DEFAULT_DEPTH: i32 = 30;

/// NNUEの重みファイルの場所を探し、最初に見つかったパスを返す。
fn find_nnue_weights() -> Option<String> {
    if let Ok(path) = std::env::var("SHOGI_NNUE_WEIGHTS") {
        if std::path::Path::new(&path).exists() {
            return Some(path);
        }
    }
    let local = "nnue_weights.json";
    if std::path::Path::new(local).exists() {
        return Some(local.to_string());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("nnue_weights.json");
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
    /// 起動時に読み込めたNNUEの重み（あれば）。
    ///
    /// Difficulty に応じて評価器を作り直すために保持する。
    network: Option<Network>,
    /// NNUE評価器の使い方の指定（環境変数 SHOGI_NNUE_MODE）。
    nnue_mode: NnueMode,
}

/// NNUE評価器の使い方の指定。
///
/// 既定（Auto）では Difficulty の段階で評価器が決まる。
/// 最終段階だけが量子化NNUEで、それ以外の段階は重み
/// ファイルがあっても手作り評価を使う。過去の強さを
/// ファイルの移動なしにいつでも選べるようにするためである。
/// Quant / F32 / Off は計測用の上書きで、段階によらず
/// 量子化NNUE / f32 NNUE / 手作り評価を強制する。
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
/// 旧指定 SHOGI_NNUE_QUANT=1 は quant の別名として残す
/// （計測用ラッパが使っているため）。
fn nnue_mode_from_env() -> NnueMode {
    match std::env::var("SHOGI_NNUE_MODE").as_deref() {
        Ok("quant") => NnueMode::Quant,
        Ok("f32") => NnueMode::F32,
        Ok("off") => NnueMode::Off,
        _ if std::env::var("SHOGI_NNUE_QUANT").is_ok_and(|v| v == "1") => NnueMode::Quant,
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

/// 段階・重みの有無・指定から、使う評価器の種類を決める。
fn select_evaluator(level: i32, has_weights: bool, mode: NnueMode) -> EvaluatorKind {
    if !has_weights || mode == NnueMode::Off {
        return EvaluatorKind::Handcrafted;
    }
    match mode {
        NnueMode::Quant => EvaluatorKind::NnueQuant,
        NnueMode::F32 => EvaluatorKind::NnueF32,
        NnueMode::Auto if level >= difficulty_count() => EvaluatorKind::NnueQuant,
        _ => EvaluatorKind::Handcrafted,
    }
}

impl Engine {
    /// 初期局面と探索器を用意する。
    ///
    /// NNUEの重みファイルの探索順は環境変数
    /// SHOGI_NNUE_WEIGHTS、カレントディレクトリ、実行ファイルの
    /// 隣の nnue_weights.json の順。重みが見つかっても、既定では
    /// 最終段階（Lv6）でのみ量子化NNUEが評価器になり、それ以外の
    /// 段階は手作り評価のままである（過去の強さの再現）。
    /// 環境変数 SHOGI_NNUE_MODE による上書きは計測用。
    fn new() -> Engine {
        let nnue_mode = nnue_mode_from_env();
        let network = find_nnue_weights().and_then(|path| Network::load(&path).ok());
        let mut engine = Engine {
            board: Board::from_sfen(STARTPOS_SFEN),
            searcher: Searcher::default(),
            difficulty: difficulty_count(),
            network,
            nnue_mode,
        };
        engine.refresh_evaluator();
        engine
    }

    /// 現在の Difficulty に合わせて評価器を選び直す。
    ///
    /// 既定では最終段階だけが量子化NNUEで、それ以外の段階は
    /// 重みファイルがあっても手作り評価を使う。環境変数の
    /// 上書きがある場合はそちらに従う。
    fn refresh_evaluator(&mut self) {
        let kind = select_evaluator(self.difficulty, self.network.is_some(), self.nnue_mode);
        if let (Some(net), EvaluatorKind::NnueF32 | EvaluatorKind::NnueQuant) =
            (&self.network, kind)
        {
            let mut infer = InferenceNet::from_network(net);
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
    fn go(&mut self, tokens: &[&str]) -> String {
        if let Some(book_move) = book::lookup(&self.board) {
            return format!("bestmove {}", book_move);
        }
        let (max_depth, time_limit, node_limit) = self.parse_go(tokens);
        let (m, _score) =
            self.searcher
                .search_bestmove(&mut self.board, max_depth, time_limit, node_limit);
        match m {
            None => "bestmove resign".to_string(),
            Some(m) => format!("bestmove {}", move_to_usi(m)),
        }
    }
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
                writeln!(out, "id name shogi-ai-rs").unwrap();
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
            "go" => writeln!(out, "{}", engine.go(&tokens)).unwrap(),
            "d" => writeln!(out, "{}", engine.board.to_sfen()).unwrap(),
            "perft" if tokens.len() >= 2 => {
                let depth: u32 = tokens[1].parse().unwrap_or(0);
                let mut board = engine.board.clone();
                writeln!(out, "perft {}", board::perft(&mut board, depth)).unwrap();
            }
            "eval" => writeln!(out, "eval {}", evaluate::evaluate(&engine.board)).unwrap(),
            _ => {}
        }
        out.flush().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // why: Difficulty の目的は過去の強さをいつでも選べることであり、
    // 重みファイルの有無で下位段階の評価器が変わってはならない。
    // 最終段階だけが量子化NNUEで、重みがなければ手作り評価に
    // 落ちる。計測用の上書き（quant/f32/off）は段階によらず効く。
    #[test]
    fn evaluator_selection_follows_level() {
        let top = difficulty_count();
        // 既定（Auto）: 下位段階は重みがあっても手作り評価。
        assert_eq!(
            select_evaluator(1, true, NnueMode::Auto),
            EvaluatorKind::Handcrafted
        );
        assert_eq!(
            select_evaluator(top - 1, true, NnueMode::Auto),
            EvaluatorKind::Handcrafted
        );
        // 最終段階は重みがあれば量子化NNUE、なければ手作り評価。
        assert_eq!(
            select_evaluator(top, true, NnueMode::Auto),
            EvaluatorKind::NnueQuant
        );
        assert_eq!(
            select_evaluator(top, false, NnueMode::Auto),
            EvaluatorKind::Handcrafted
        );
        // 上書き: 段階によらず強制できる。
        assert_eq!(
            select_evaluator(1, true, NnueMode::Quant),
            EvaluatorKind::NnueQuant
        );
        assert_eq!(
            select_evaluator(top, true, NnueMode::F32),
            EvaluatorKind::NnueF32
        );
        assert_eq!(
            select_evaluator(top, true, NnueMode::Off),
            EvaluatorKind::Handcrafted
        );
        // 重みがなければ上書きでもNNUEにはならない。
        assert_eq!(
            select_evaluator(1, false, NnueMode::Quant),
            EvaluatorKind::Handcrafted
        );
    }
}
