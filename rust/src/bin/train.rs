//! 教師データからNNUEの重みを学習するツール（Rust版）。
//!
//! 各レコードの目標は、探索評価値が示す勝率と実際の勝敗を半々に
//! 混ぜたものを、評価値の物差し（尺度400のロジット）へ戻して作る。
//! データを学習用と検証用に分け、エポックごとに両方の誤差を表示
//! しながら学習する。保存するのは最終エポックの重みではなく、
//! 検証誤差が最小だったエポックの重み（過学習の回避）。
//! Python版 tools/train.py と同じ手順。
//!
//! 使い方:
//!   train --data base.jsonl --data augmented.jsonl \
//!       --epochs 20 --out nnue_weights.json
//!
//! --raw-score を付けると、目標を探索評価値そのものにする（勝率への
//! 変換とクランプをしない）。深い探索で付け直したラベルのように、
//! 評価値の尺度をそのまま学習したい場合に使う。詰みスコア級の
//! サンプル（|score| >= 10000）は評価値ではなく詰み手数なので除く。
//! --init 重みJSON を付けると、その重みから学習を始める（微調整）。
//! 特徴抽出は初期重みの特徴量版（w1行数）に追随するため、v2初期値
//! （8110行、expand_v2で生成）を与えれば特徴量v2で学習する。
//! 生スコア目標は誤差が大きくランダム初期化では活性化が死にやすい
//! ため、学習済みの重みから小さい学習率で尺度だけを伸ばす用途を想定。
//!
//! オプション --outcome-lambda λ を付けると、損失を勝率空間の
//! WDL 損失にする（EXP-0042）。
//! loss = (sigmoid(pred/scale) - p_target)^2、
//! p_target = (1-λ)sigmoid(score/scale) + λ·result。
//! scale は --outcome-scale（既定1400、スコアと実勝率の較正から
//! 決める）。このとき result は実際の勝敗（先手視点 1/0/0.5）で
//! なければならない。詰みスコア級のサンプルは生スコア目標と
//! 同じく除外する。
//!
//! --delta-weight 重み を付けると、水準の学習に加えて差分学習を行う
//! （ADR-0011）。各サンプルについてランダムな子局面を作り、NNUE の
//! 親子評価差が手作り評価の親子評価差に近づくよう補助損失を加える。
//! 探索木の膨張の主因が評価の局所的なギザギザだと診断されたためで、
//! 水準の当てはまりだけでは差分の一貫性が残らないことへの対処。
//! 重み 0（既定）では差分学習は行わない。

use shogi_ai_rs::board::Board;
use shogi_ai_rs::evaluate::evaluate;
use shogi_ai_rs::nnue::{extract_features_for, Network, Rng, SCORE_SCALE};

/// 引数から --キー 値 の値を取り出す（複数指定は data 用に別途処理）。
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

/// 引数から --data の値をすべて取り出す。
fn arg_all(args: &[String], key: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == key {
            values.push(args[i + 1].clone());
        }
        i += 1;
    }
    values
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

/// 探索評価値と勝敗から、目標スコア（評価値の物差し）を作る。
fn target_score(score: f64, result: f64) -> f64 {
    let p = (0.5 * sigmoid(score / SCORE_SCALE) + 0.5 * result).clamp(0.02, 0.98);
    SCORE_SCALE * (p / (1.0 - p)).ln()
}

/// 勝敗混合（WDL）の目標勝率 p_target を作る（EXP-0042）。
///
/// p_target = (1-λ)·sigmoid(score/scale) + λ·result。scale は
/// スコアと実勝率の較正から決める定数で、SCORE_SCALE（400）とは
/// 別に持つ。教師スコアの尺度では勝率が過度に極端になるため
/// （ラウンド33の較正測定で最適 scale≈1450）。
fn wdl_target_p(score: f64, result: f64, lambda: f64, scale: f64) -> f64 {
    (1.0 - lambda) * sigmoid(score / scale) + lambda * result
}

/// 勝敗混合損失 (sigmoid(pred/scale) - p_target)^2 の出力勾配。
///
/// 正規化係数200を掛け、λ=0・p=0.5近傍で既存のcp空間MSE勾配
/// （2(pred-score)/400^2）と大きさを揃える（比は約0.0051）。
/// 学習率のレジームを生スコア学習と共通にするため。
fn wdl_grad(pred: f64, score: f64, result: f64, lambda: f64, scale: f64) -> f64 {
    let p = sigmoid(pred / scale);
    let p_target = wdl_target_p(score, result, lambda, scale);
    200.0 * 2.0 * (p - p_target) * p * (1.0 - p) / scale
}

/// JSONLの1行から数値フィールドを取り出す。
fn extract_number(line: &str, key: &str) -> Option<f64> {
    let pattern = format!("\"{key}\": ");
    let start = line.find(&pattern)? + pattern.len();
    let token: String = line[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
        .collect();
    token.parse().ok()
}

/// JSONLの1行から "sfen" の値を取り出す。
fn extract_sfen(line: &str) -> Option<String> {
    let key = "\"sfen\": \"";
    let start = line.find(key)? + key.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

/// 学習目標の作り方（モードと勝敗混合のパラメータ）。
struct TargetParams {
    /// 生スコア目標（--raw-score）。
    raw_score: bool,
    /// 勝敗混合の重み λ。0 より大きいとき混合目標を使う。
    outcome_lambda: f64,
    /// 勝敗混合の sigmoid スケール。
    outcome_scale: f64,
}

impl TargetParams {
    /// スコアと勝敗から目標を作る。除外すべきサンプルは None。
    ///
    /// 生スコアと勝敗混合では、詰みスコア級（|score| >= 10000）を
    /// 除外する（目標が評価値の尺度でないため。サンプル集合を
    /// EXP-0041 と同一に保つ意味もある）。
    fn target(&self, score: f64, result: f64) -> Option<f64> {
        if self.outcome_lambda > 0.0 {
            // 勝敗混合では目標勝率を学習時に score/result から作る
            // ため、target 欄にはスコアを保持する（指標記録用）。
            if score.abs() >= 10000.0 {
                return None;
            }
            Some(score)
        } else if self.raw_score {
            if score.abs() >= 10000.0 {
                return None;
            }
            Some(score)
        } else {
            Some(target_score(score, result))
        }
    }
}

/// 学習サンプル1件（目標に加え、指標記録用のスコアと勝敗を持つ）。
#[derive(Clone)]
struct Sample<T> {
    /// 特徴量列または局面。
    input: T,
    /// 学習目標スコア。
    target: f64,
    /// 教師スコア（スコアのみ損失の記録用）。
    score: f64,
    /// 実際の勝敗（Brier の記録用）。
    result: f64,
}

/// 教師レコード1行の適合検査（学習開始前の入口検査）。
///
/// result フィールドは生成経路で意味が違う: selfplay では実際の
/// 勝敗（0/0.5/1）、relabel/augment では探索評価値の勝率換算値。
/// 勝敗混合（WDL）学習は実際の勝敗を前提とするため、換算値が
/// 混ざると目標が二重に換算される。由来フィールドが無い現形式
/// では値の形で検出する（0.5 の由来は判別できない留保付き。
/// 構造相談2026-12-24）。欠落・範囲外も、黙って飛ばさず
/// 不適合として返す。
fn validate_record(line: &str, params: &TargetParams) -> Result<(String, f64, f64), String> {
    let sfen = extract_sfen(line).ok_or("sfen が読めない")?;
    let score = extract_number(line, "score").ok_or("score が読めない")?;
    let result = extract_number(line, "result").ok_or("result が読めない")?;
    if !score.is_finite() {
        return Err(format!("score が有限でない: {score}"));
    }
    if !result.is_finite() || !(0.0..=1.0).contains(&result) {
        return Err(format!("result が 0..=1 の範囲外: {result}"));
    }
    if params.outcome_lambda > 0.0 && result != 0.0 && result != 0.5 && result != 1.0 {
        return Err(format!(
            "勝敗混合学習では result は実際の勝敗（0/0.5/1）でなければならない: {result}（勝率換算値の混入の疑い）"
        ));
    }
    Ok((sfen, score, result))
}

/// JSONLファイルをサンプルの列に変換する。
///
/// 不適合レコードがあれば学習を始めずに止める（形式の取り違えを
/// 件数減少として見逃さないため）。
fn load_samples(path: &str, params: &TargetParams, input_dim: usize) -> Vec<Sample<Vec<u32>>> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut samples = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (sfen, score, result) = validate_record(line, params)
            .unwrap_or_else(|e| panic!("教師データ不適合 {path}:{}: {e}", i + 1));
        let Some(target) = params.target(score, result) else {
            continue;
        };
        let board = Board::from_sfen(&sfen);
        samples.push(Sample {
            input: extract_features_for(&board, input_dim),
            target,
            score,
            result,
        });
    }
    samples
}

/// JSONLファイルを局面保持のサンプル列に変換する。
///
/// 差分学習では子局面を作るために局面そのものが必要なため、
/// load_samples と同じ目標計算で局面を保持する版を用意する。
fn load_samples_with_boards(path: &str, params: &TargetParams) -> Vec<Sample<Board>> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut samples = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (sfen, score, result) = validate_record(line, params)
            .unwrap_or_else(|e| panic!("教師データ不適合 {path}:{}: {e}", i + 1));
        let Some(target) = params.target(score, result) else {
            continue;
        };
        samples.push(Sample {
            input: Board::from_sfen(&sfen),
            target,
            score,
            result,
        });
    }
    samples
}

/// 親局面からランダムな合法手を1つ指した子局面の特徴量と、
/// 手作り評価の親子評価差（先手視点同士の差）を返す。
fn random_child(board: &Board, rng: &mut Rng, input_dim: usize) -> Option<(Vec<u32>, f64)> {
    let mut parent = board.clone();
    let legal = parent.legal_moves();
    if legal.is_empty() {
        return None;
    }
    let m = legal[rng.below(legal.len())];
    let mut child = parent.clone();
    child.make_move(m);
    let d = (evaluate(&child) - evaluate(&parent)) as f64;
    Some((extract_features_for(&child, input_dim), d))
}

/// 学習中の最良重みの追跡とチェックポイント保存。
///
/// ホールドアウト損失が改善するたびに、その時点の重みを保存先へ
/// 即時に書き出す。学習プロセスが実行環境の再起動などで中断され
/// ても、最良の重みがファイルに残るための仕組み。
struct BestTracker {
    /// これまでの最小のホールドアウト損失。
    best_holdout: f64,
    /// 最良だった時点の重みの控え（終了時の復元用）。
    best_state: Option<Network>,
    /// 最良だったエポック番号（1始まり）。
    best_epoch: usize,
}

impl BestTracker {
    /// 空のトラッカーを作る。
    fn new() -> Self {
        BestTracker {
            best_holdout: f64::INFINITY,
            best_state: None,
            best_epoch: 0,
        }
    }

    /// 1エポック分の結果を観測する。
    ///
    /// ホールドアウト損失が改善していれば最良状態を更新し、
    /// 保存先が指定されていれば重みをその場で書き出す。
    fn observe(
        &mut self,
        network: &Network,
        holdout_loss: f64,
        epoch: usize,
        out_path: Option<&str>,
    ) {
        if holdout_loss < self.best_holdout {
            self.best_holdout = holdout_loss;
            self.best_state = Some(network.clone());
            self.best_epoch = epoch;
            if let Some(path) = out_path {
                network.save(path).unwrap();
                println!("checkpoint: epoch {epoch} holdout {holdout_loss:.4} -> {path}");
            }
        }
    }

    /// 最良だったエポック番号を返す。
    fn best_epoch(&self) -> usize {
        self.best_epoch
    }

    /// 最良のホールドアウト損失を返す。
    fn best_holdout(&self) -> f64 {
        self.best_holdout
    }

    /// 最良の重みを取り出す。
    fn into_best(self) -> Option<Network> {
        self.best_state
    }
}

/// 差分学習を含む学習ループ（--delta-weight 指定時）。
///
/// 水準の学習と差分学習をサンプルごとに交互に行う。検証誤差
/// （水準損失）が最小だったエポックの重みを保存する点は通常の
/// 学習と同じ。
/// 予測値列から（目標損失、スコアのみ損失、勝敗Brier）を集計する。
///
/// 目標損失は勝敗混合時（λ>0）は sigmoid 空間MSE、それ以外は
/// 既存のcp空間MSE。候補選択はこの目標損失で行う。
fn aggregate_metrics<T>(
    samples: &[Sample<T>],
    preds: &[f64],
    params: &TargetParams,
) -> (f64, f64, f64) {
    let n = samples.len() as f64;
    let mut target_loss = 0.0;
    let mut score_loss = 0.0;
    let mut brier = 0.0;
    for (s, pred) in samples.iter().zip(preds) {
        if params.outcome_lambda > 0.0 {
            let p = sigmoid(pred / params.outcome_scale);
            let p_target = wdl_target_p(
                s.score,
                s.result,
                params.outcome_lambda,
                params.outcome_scale,
            );
            target_loss += (p - p_target) * (p - p_target);
        } else {
            let d = (pred - s.target) / SCORE_SCALE;
            target_loss += d * d;
        }
        let d = (pred - s.score) / SCORE_SCALE;
        score_loss += d * d;
        let p = sigmoid(pred / params.outcome_scale);
        brier += (p - s.result) * (p - s.result);
    }
    (target_loss / n, score_loss / n, brier / n)
}

/// 指標の表示用サフィックス（勝敗混合時のみスコア損失とBrierを足す）。
fn metrics_suffix(params: &TargetParams, score_loss: f64, brier: f64) -> String {
    if params.outcome_lambda > 0.0 {
        format!(" holdout_score={score_loss:.4} holdout_brier={brier:.4}")
    } else {
        String::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn run_delta_training(
    data_paths: &[String],
    epochs: usize,
    lr0: f64,
    seed: u64,
    out_path: &str,
    params: &TargetParams,
    delta_weight: f64,
    init_path: &str,
    l1: usize,
) {
    let mut rng = Rng::new(seed);
    let mut positions = Vec::new();
    for path in data_paths {
        positions.extend(load_samples_with_boards(path, params));
    }
    shuffle(&mut positions, &mut rng);
    let holdout: Vec<Sample<Board>> = positions.iter().step_by(10).cloned().collect();
    let mut train: Vec<Sample<Board>> = positions
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    println!("samples: train={} holdout={}", train.len(), holdout.len());
    let mut network = match init_path {
        "" => Network::new_with_l1(seed, l1),
        path => Network::load(path).expect("初期重みを読み込めません"),
    };
    // 特徴抽出は初期重みの特徴量版に合わせる（v2初期重みなら
    // 持ち駒上限引き上げ＋手番特徴で学習する）。
    let input_dim = network.input_dim();
    let metrics_of = |net: &Network, samples: &[Sample<Board>]| -> (f64, f64, f64) {
        let preds: Vec<f64> = samples
            .iter()
            .map(|s| net.forward(&extract_features_for(&s.input, input_dim)))
            .collect();
        aggregate_metrics(samples, &preds, params)
    };
    let (train_loss, _, _) = metrics_of(&network, &train);
    let (holdout_loss, hs, hb) = metrics_of(&network, &holdout);
    println!(
        "initial loss: train={train_loss:.4} holdout={holdout_loss:.4}{}",
        metrics_suffix(params, hs, hb)
    );
    let mut tracker = BestTracker::new();
    for epoch in 0..epochs {
        let lr = lr0 * 0.85f64.powi(epoch as i32);
        shuffle(&mut train, &mut rng);
        for (idx, sample) in train.iter().enumerate() {
            let parent_features = extract_features_for(&sample.input, input_dim);
            if params.outcome_lambda > 0.0 {
                let pred = network.forward(&parent_features);
                let g = wdl_grad(
                    pred,
                    sample.score,
                    sample.result,
                    params.outcome_lambda,
                    params.outcome_scale,
                );
                network.train_sample_grad(&parent_features, g, lr);
            } else {
                network.train_sample(&parent_features, sample.target, lr);
            }
            let mut crng = Rng::new(seed ^ ((epoch as u64) << 32) ^ (idx as u64));
            if let Some((child_features, d_pst)) = random_child(&sample.input, &mut crng, input_dim)
            {
                network.train_delta_pair(
                    &parent_features,
                    &child_features,
                    d_pst,
                    delta_weight,
                    lr,
                );
            }
        }
        let (train_loss, _, _) = metrics_of(&network, &train);
        let (holdout_loss, hs, hb) = metrics_of(&network, &holdout);
        println!(
            "epoch {}/{} (lr={:.3}): train={train_loss:.4} holdout={holdout_loss:.4}{}",
            epoch + 1,
            epochs,
            lr,
            metrics_suffix(params, hs, hb)
        );
        tracker.observe(&network, holdout_loss, epoch + 1, Some(out_path));
    }
    let best_holdout = tracker.best_holdout();
    let best_epoch = tracker.best_epoch();
    if let Some(best) = tracker.into_best() {
        network = best;
    }
    println!("best holdout {best_holdout:.4} at epoch {best_epoch}");
    network.save(out_path).unwrap();
    println!("saved weights -> {out_path}");
}

/// スライスをシャッフルする（Fisher-Yates法）。
fn shuffle<T>(values: &mut [T], rng: &mut Rng) {
    if values.len() < 2 {
        return;
    }
    for i in (1..values.len()).rev() {
        let j = rng.below(i + 1);
        values.swap(i, j);
    }
}

/// エントリポイント。引数を読み、学習して重みを保存する。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data_paths = arg_all(&args, "--data");
    let epochs: usize = arg(&args, "--epochs", "20").parse().unwrap();
    let lr0: f64 = arg(&args, "--lr", "0.1").parse().unwrap();
    let seed: u64 = arg(&args, "--seed", "7").parse().unwrap();
    let out_path = arg(&args, "--out", "nnue_weights.json");
    let params = TargetParams {
        raw_score: args.iter().any(|a| a == "--raw-score"),
        outcome_lambda: arg(&args, "--outcome-lambda", "0").parse().unwrap(),
        outcome_scale: arg(&args, "--outcome-scale", "1400").parse().unwrap(),
    };
    let delta_weight: f64 = arg(&args, "--delta-weight", "0").parse().unwrap();
    // 第1層の幅（--init を使う場合は重みファイルの幅が優先される）。
    let l1: usize = arg(&args, "--l1", "64").parse().unwrap();
    if delta_weight > 0.0 {
        let init_path = arg(&args, "--init", "");
        run_delta_training(
            &data_paths,
            epochs,
            lr0,
            seed,
            &out_path,
            &params,
            delta_weight,
            &init_path,
            l1,
        );
        return;
    }

    let mut rng = Rng::new(seed);
    // 特徴抽出は初期重みの特徴量版に合わせる。初期重みなしはv1。
    let input_dim = match arg(&args, "--init", "").as_str() {
        "" => shogi_ai_rs::nnue::INPUT_DIM,
        init_path => Network::load(init_path)
            .expect("初期重みを読み込めません")
            .input_dim(),
    };
    let mut samples = Vec::new();
    for path in &data_paths {
        samples.extend(load_samples(path, &params, input_dim));
    }
    shuffle(&mut samples, &mut rng);
    let holdout: Vec<Sample<Vec<u32>>> = samples.iter().step_by(10).cloned().collect();
    let mut train: Vec<Sample<Vec<u32>>> = samples
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    println!("samples: train={} holdout={}", train.len(), holdout.len());
    let metrics_of = |net: &Network, samples: &[Sample<Vec<u32>>]| -> (f64, f64, f64) {
        let preds: Vec<f64> = samples.iter().map(|s| net.forward(&s.input)).collect();
        aggregate_metrics(samples, &preds, &params)
    };

    let mut network = match arg(&args, "--init", "").as_str() {
        "" => Network::new_with_l1(seed, l1),
        init_path => Network::load(init_path).expect("初期重みを読み込めません"),
    };
    let (train_loss, _, _) = metrics_of(&network, &train);
    let (holdout_loss, hs, hb) = metrics_of(&network, &holdout);
    println!(
        "initial loss: train={train_loss:.4} holdout={holdout_loss:.4}{}",
        metrics_suffix(&params, hs, hb)
    );
    let mut tracker = BestTracker::new();
    for epoch in 0..epochs {
        let lr = lr0 * 0.85f64.powi(epoch as i32);
        shuffle(&mut train, &mut rng);
        for sample in &train {
            if params.outcome_lambda > 0.0 {
                let pred = network.forward(&sample.input);
                let g = wdl_grad(
                    pred,
                    sample.score,
                    sample.result,
                    params.outcome_lambda,
                    params.outcome_scale,
                );
                network.train_sample_grad(&sample.input, g, lr);
            } else {
                network.train_sample(&sample.input, sample.target, lr);
            }
        }
        let (train_loss, _, _) = metrics_of(&network, &train);
        let (holdout_loss, hs, hb) = metrics_of(&network, &holdout);
        println!(
            "epoch {}/{} (lr={:.3}): train={train_loss:.4} holdout={holdout_loss:.4}{}",
            epoch + 1,
            epochs,
            lr,
            metrics_suffix(&params, hs, hb)
        );
        tracker.observe(&network, holdout_loss, epoch + 1, Some(&out_path));
    }
    let best_holdout = tracker.best_holdout();
    let best_epoch = tracker.best_epoch();
    if let Some(best) = tracker.into_best() {
        network = best;
    }
    println!("best holdout {best_holdout:.4} at epoch {best_epoch}");
    network.save(&out_path).unwrap();
    println!("saved weights -> {out_path}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// テスト用の一時ファイルパス（テストごとに一意）。
    ///
    /// why: チェックポイント保存はファイルへの書き出しそのものが
    /// 振る舞いなので、実ファイルで検証する。
    fn temp_path(tag: &str) -> String {
        let dir = std::env::temp_dir();
        let path = dir.join(format!(
            "shogi_train_test_{}_{}.json",
            tag,
            std::process::id()
        ));
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn チェックポイントは改善したエポックの重みを即時に保存する() {
        // why: 学習が中断されても最良の重みが残ることがこの機能の
        // 目的であり、学習終了を待たずに保存されることを固定する。
        let path = temp_path("improve");
        let _ = std::fs::remove_file(&path);
        let mut tracker = BestTracker::new();
        let net = Network::new_with_l1(42, 8);
        tracker.observe(&net, 1.5, 1, Some(&path));
        assert!(std::path::Path::new(&path).exists());
        let loaded = Network::load(&path).unwrap();
        let feats: Vec<u32> = vec![0, 10, 20];
        // 重みファイルの JSON 形式は保存時に丸めるため、読み戻した
        // 値は厳密には一致しない。許容誤差内で一致すれば、その
        // エポックの重みが保存されたとみなす。
        assert!((loaded.forward(&feats) - net.forward(&feats)).abs() < 1e-6);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn チェックポイントは悪化したエポックでは上書きしない() {
        // why: 途中保存が最良でない重みで置き換わると、中断時に
        // 悪い重みだけが残る事故になるため、改善時のみ書くことを
        // 固定する。
        let path = temp_path("worse");
        let _ = std::fs::remove_file(&path);
        let mut tracker = BestTracker::new();
        let good = Network::new_with_l1(42, 8);
        tracker.observe(&good, 1.5, 1, Some(&path));
        let before = std::fs::read_to_string(&path).unwrap();
        let other = Network::new_with_l1(99, 8);
        tracker.observe(&other, 1.8, 2, Some(&path));
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(before, after);
        assert_eq!(tracker.best_epoch(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn 勝敗混合勾配は予測が目標に一致すれば0になる() {
        // why: λ=0 で予測=教師スコアなら更新が起きないことが、
        // 帰属分離（変更は勝敗混合だけ）の前提。
        for score in [-2000.0, -400.0, 0.0, 300.0, 1500.0] {
            let g = wdl_grad(score, score, 1.0, 0.0, 1400.0);
            assert!(g.abs() < 1e-12, "score={score} g={g}");
        }
    }

    #[test]
    fn 勝敗混合勾配の向きと大きさ() {
        // why: 勝ちは予測を上げる向き（勾配は負）、負けは下げる向きに
        // 働き、大きさが既存cp-MSEの勾配レジームと同程度であることを
        // 固定する（正規化係数K=200の根拠）。
        let win = wdl_grad(0.0, 0.0, 1.0, 1.0 / 3.0, 1400.0);
        let draw = wdl_grad(0.0, 0.0, 0.5, 1.0 / 3.0, 1400.0);
        let loss = wdl_grad(0.0, 0.0, 0.0, 1.0 / 3.0, 1400.0);
        assert!(win < draw && draw < loss);
        assert!(draw.abs() < 1e-12);
        // p=0.5, p_target=2/3: g = 200*2*(0.5-2/3)*0.25/1400
        let expected = 200.0 * 2.0 * (0.5 - 2.0 / 3.0) * 0.25 / 1400.0;
        assert!((win - expected).abs() < 1e-12);
        // 極端な予測では勾配が消える（sigmoid空間MSEの性質）
        let extreme = wdl_grad(20000.0, 0.0, 0.0, 1.0 / 3.0, 1400.0);
        assert!(extreme.abs() < 1e-6);
    }

    #[test]
    fn 適合検査は正常な自己対局レコードを受理する() {
        // why: Round 55本生成データ（resultは実際の勝敗）で学習が
        // 止まらないことが、適合検査導入の前提。
        let params = TargetParams {
            raw_score: false,
            outcome_lambda: 1.0 / 3.0,
            outcome_scale: 1050.0,
        };
        for result in ["0", "0.5", "1"] {
            let line = format!(
                "{{\"sfen\": \"lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1\", \"score\": 120, \"result\": {result}}}"
            );
            assert!(validate_record(&line, &params).is_ok(), "result={result}");
        }
    }

    #[test]
    fn 適合検査は勝敗混合で換算値resultを拒否する() {
        // why: relabel/augment経路のresultは探索評価値の勝率換算で、
        // WDL学習に混ぜると目標が二重に換算される。由来フィールドが
        // 無い現形式では、値の形（0/0.5/1以外）で検出する。
        let params = TargetParams {
            raw_score: false,
            outcome_lambda: 1.0 / 3.0,
            outcome_scale: 1050.0,
        };
        let line = "{\"sfen\": \"lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1\", \"score\": 120, \"result\": 0.731058}";
        assert!(validate_record(line, &params).is_err());
    }

    #[test]
    fn 適合検査は欠落と範囲外を拒否する() {
        // why: 従来は読めない行を黙って飛ばしていたため、形式の
        // 取り違えが件数減少としてしか現れなかった。
        let params = TargetParams {
            raw_score: false,
            outcome_lambda: 0.0,
            outcome_scale: 1400.0,
        };
        assert!(validate_record("{\"sfen\": \"x\"}", &params).is_err());
        let out_of_range = "{\"sfen\": \"lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1\", \"score\": 0, \"result\": 1.5}";
        assert!(validate_record(out_of_range, &params).is_err());
    }

    #[test]
    fn v2初期値では特徴抽出がv2に追随する() {
        // why: ラウンド56はv2初期値（8110行）で学習するため、
        // 教師データの特徴抽出が初期重みの版に追随しなければ
        // 手番特徴と上限超持ち駒バケットが学習に入らない。
        // 適合検査（validate_record）は版によらず通ることも
        // あわせて固定する。
        use shogi_ai_rs::nnue::{
            hand_feature_v2, hand_order, stm_feature, INPUT_DIM, INPUT_DIM_V2,
        };
        let path = temp_path("v2samples");
        std::fs::write(
            &path,
            "{\"sfen\": \"8k/9/9/3K5/9/9/9/9/9 b 6P4G 1\", \"score\": 120, \"result\": 1}\n",
        )
        .unwrap();
        let params = TargetParams {
            raw_score: false,
            outcome_lambda: 1.0 / 3.0,
            outcome_scale: 1050.0,
        };
        let samples = load_samples(&path, &params, INPUT_DIM_V2);
        assert_eq!(samples.len(), 1);
        let feats = &samples[0].input;
        assert!(feats.contains(&(stm_feature(1) as u32)));
        let pawn = hand_order(1).unwrap();
        assert!(feats.contains(&(hand_feature_v2(1, false, pawn, 6) as u32)));
        assert!(feats.iter().all(|&f| (f as usize) < INPUT_DIM_V2));
        // v1では手番特徴は現れず、特徴はv1次元に収まる。
        let samples = load_samples(&path, &params, INPUT_DIM);
        assert!(samples[0].input.iter().all(|&f| (f as usize) < INPUT_DIM));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn 保存先なしでも最良の状態を保持する() {
        // why: チェックポイントは保存先の有無と独立に、最良状態の
        // 追跡（終了時の復元用）が壊れないことを固定する。
        let mut tracker = BestTracker::new();
        let first = Network::new_with_l1(42, 8);
        let second = Network::new_with_l1(99, 8);
        tracker.observe(&first, 1.5, 1, None);
        tracker.observe(&second, 1.8, 2, None);
        assert_eq!(tracker.best_epoch(), 1);
        let best = tracker.into_best().unwrap();
        let feats: Vec<u32> = vec![1, 2, 3];
        assert_eq!(best.forward(&feats), first.forward(&feats));
    }
}
