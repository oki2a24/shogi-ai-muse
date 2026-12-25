//! NNUE推論の検証用ツール。
//!
//! 使い方: nnue_eval <重みJSONのパス>
//! 標準入力からSFENを1行ずつ読み、各局面のNNUE評価値（先手視点、
//! 整数に丸め）を標準出力に1行ずつ書く。Python版との一致確認に使う。

use std::io::{BufRead, Write};

use shogi_ai_rs::board::Board;
use shogi_ai_rs::nnue::{extract_features_for, Network};

/// エントリポイント。引数の重みを読み、SFENごとの評価値を出す。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let net = Network::load(&args[1]).expect("重みを読み込めません");
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let sfen = line.trim();
        if sfen.is_empty() {
            continue;
        }
        let board = Board::from_sfen(sfen);
        let value = net
            .forward(&extract_features_for(&board, net.input_dim()))
            .round() as i64;
        writeln!(out, "{value}").unwrap();
    }
}
