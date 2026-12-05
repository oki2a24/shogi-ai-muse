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
}

impl Engine {
    /// 初期局面と探索器を用意する。
    ///
    /// NNUEの重みファイルが見つかれば学習型評価を使い、
    /// なければ手作り評価を使う。探索順は環境変数
    /// SHOGI_NNUE_WEIGHTS、カレントディレクトリ、実行ファイルの
    /// 隣の nnue_weights.json の順。
    ///
    /// 環境変数 SHOGI_NNUE_QUANT=1 があれば、推論の尾部を
    /// 量子化した整数演算で計算する（EXP-0020 の速度検証用）。
    fn new() -> Engine {
        let mut searcher = Searcher::default();
        if let Some(path) = find_nnue_weights() {
            if let Ok(net) = Network::load(&path) {
                let mut infer = InferenceNet::from_network(&net);
                if std::env::var("SHOGI_NNUE_QUANT").is_ok_and(|v| v == "1") {
                    infer.enable_quantized_tail();
                }
                searcher.set_evaluator(Evaluator::Nnue(Box::new(infer)));
            }
        }
        Engine {
            board: Board::from_sfen(STARTPOS_SFEN),
            searcher,
            difficulty: difficulty_count(),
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
