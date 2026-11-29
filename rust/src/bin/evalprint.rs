//! 手作り評価関数の値を局面ごとに表示する開発用ツール。
//!
//! 標準入力から SFEN を1行ずつ読み、各行について evaluate() の値
//! （先手視点）を標準出力に1行ずつ出す。評価関数のリファクタリング
//! 前後で全局面の値が一致するかを検証するために使う。

use shogi_ai_rs::board::Board;
use shogi_ai_rs::evaluate::evaluate;
use std::io::BufRead;

fn main() {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let sfen = line.trim();
        if sfen.is_empty() {
            continue;
        }
        let board = Board::from_sfen(sfen);
        println!("{}", evaluate(&board));
    }
}
