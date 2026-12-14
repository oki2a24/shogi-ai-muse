//! 将棋エンジンのライブラリ部分。盤面・定跡・手作り評価・探索・NNUEを
//! 提供し、USIエンジン本体（main.rs）と学習・データ生成ツール
//! （src/bin/）から共有する。

pub mod board;
pub mod book;
pub mod evaluate;
pub mod mate;
pub mod nnue;
pub mod search;
#[cfg(test)]
pub mod testutil;
