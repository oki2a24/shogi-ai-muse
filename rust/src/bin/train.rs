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
//! 生スコア目標は誤差が大きくランダム初期化では活性化が死にやすい
//! ため、学習済みの重みから小さい学習率で尺度だけを伸ばす用途を想定。
//!
//! --delta-weight 重み を付けると、水準の学習に加えて差分学習を行う
//! （ADR-0011）。各サンプルについてランダムな子局面を作り、NNUE の
//! 親子評価差が手作り評価の親子評価差に近づくよう補助損失を加える。
//! 探索木の膨張の主因が評価の局所的なギザギザだと診断されたためで、
//! 水準の当てはまりだけでは差分の一貫性が残らないことへの対処。
//! 重み 0（既定）では差分学習は行わない。

use shogi_ai_rs::board::Board;
use shogi_ai_rs::evaluate::evaluate;
use shogi_ai_rs::nnue::{extract_features, Network, Rng, SCORE_SCALE};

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

/// JSONLファイルを (特徴量列, 目標スコア) の列に変換する。
///
/// raw_score が真なら目標は探索評価値そのものとし、詰みスコア級の
/// サンプルは目標が評価値の尺度でないため除外する。偽なら従来通り
/// 探索評価値と勝敗を混ぜた目標を作る。
fn load_samples(path: &str, raw_score: bool) -> Vec<(Vec<u32>, f64)> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut samples = Vec::new();
    for line in text.lines() {
        let (Some(sfen), Some(score), Some(result)) = (
            extract_sfen(line),
            extract_number(line, "score"),
            extract_number(line, "result"),
        ) else {
            continue;
        };
        let target = if raw_score {
            if score.abs() >= 10000.0 {
                continue;
            }
            score
        } else {
            target_score(score, result)
        };
        let board = Board::from_sfen(&sfen);
        samples.push((extract_features(&board), target));
    }
    samples
}

/// JSONLファイルを (局面, 目標スコア) の列に変換する。
///
/// 差分学習では子局面を作るために局面そのものが必要なため、
/// load_samples と同じ目標計算で局面を保持する版を用意する。
fn load_samples_with_boards(path: &str, raw_score: bool) -> Vec<(Board, f64)> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut samples = Vec::new();
    for line in text.lines() {
        let (Some(sfen), Some(score), Some(result)) = (
            extract_sfen(line),
            extract_number(line, "score"),
            extract_number(line, "result"),
        ) else {
            continue;
        };
        let target = if raw_score {
            if score.abs() >= 10000.0 {
                continue;
            }
            score
        } else {
            target_score(score, result)
        };
        samples.push((Board::from_sfen(&sfen), target));
    }
    samples
}

/// 親局面からランダムな合法手を1つ指した子局面の特徴量と、
/// 手作り評価の親子評価差（先手視点同士の差）を返す。
fn random_child(board: &Board, rng: &mut Rng) -> Option<(Vec<u32>, f64)> {
    let mut parent = board.clone();
    let legal = parent.legal_moves();
    if legal.is_empty() {
        return None;
    }
    let m = legal[rng.below(legal.len())];
    let mut child = parent.clone();
    child.make_move(m);
    let d = (evaluate(&child) - evaluate(&parent)) as f64;
    Some((extract_features(&child), d))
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
#[allow(clippy::too_many_arguments)]
fn run_delta_training(
    data_paths: &[String],
    epochs: usize,
    lr0: f64,
    seed: u64,
    out_path: &str,
    raw_score: bool,
    delta_weight: f64,
    init_path: &str,
    l1: usize,
) {
    let mut rng = Rng::new(seed);
    let mut positions = Vec::new();
    for path in data_paths {
        positions.extend(load_samples_with_boards(path, raw_score));
    }
    shuffle(&mut positions, &mut rng);
    let holdout: Vec<(Board, f64)> = positions.iter().step_by(10).cloned().collect();
    let mut train: Vec<(Board, f64)> = positions
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    println!("samples: train={} holdout={}", train.len(), holdout.len());
    let level_of = |net: &Network, samples: &[(Board, f64)]| -> f64 {
        let feats: Vec<(Vec<u32>, f64)> = samples
            .iter()
            .map(|(b, t)| (extract_features(b), *t))
            .collect();
        net.mean_loss(&feats)
    };
    let mut network = match init_path {
        "" => Network::new_with_l1(seed, l1),
        path => Network::load(path).expect("初期重みを読み込めません"),
    };
    println!(
        "initial loss: train={:.4} holdout={:.4}",
        level_of(&network, &train),
        level_of(&network, &holdout)
    );
    let mut tracker = BestTracker::new();
    for epoch in 0..epochs {
        let lr = lr0 * 0.85f64.powi(epoch as i32);
        shuffle(&mut train, &mut rng);
        for (idx, (board, target)) in train.iter().enumerate() {
            let parent_features = extract_features(board);
            network.train_sample(&parent_features, *target, lr);
            let mut crng = Rng::new(seed ^ ((epoch as u64) << 32) ^ (idx as u64));
            if let Some((child_features, d_pst)) = random_child(board, &mut crng) {
                network.train_delta_pair(
                    &parent_features,
                    &child_features,
                    d_pst,
                    delta_weight,
                    lr,
                );
            }
        }
        let holdout_loss = level_of(&network, &holdout);
        println!(
            "epoch {}/{} (lr={:.3}): train={:.4} holdout={:.4}",
            epoch + 1,
            epochs,
            lr,
            level_of(&network, &train),
            holdout_loss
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
    let raw_score = args.iter().any(|a| a == "--raw-score");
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
            raw_score,
            delta_weight,
            &init_path,
            l1,
        );
        return;
    }

    let mut rng = Rng::new(seed);
    let mut samples = Vec::new();
    for path in &data_paths {
        samples.extend(load_samples(path, raw_score));
    }
    shuffle(&mut samples, &mut rng);
    let holdout: Vec<(Vec<u32>, f64)> = samples.iter().step_by(10).cloned().collect();
    let mut train: Vec<(Vec<u32>, f64)> = samples
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    println!("samples: train={} holdout={}", train.len(), holdout.len());

    let mut network = match arg(&args, "--init", "").as_str() {
        "" => Network::new_with_l1(seed, l1),
        init_path => Network::load(init_path).expect("初期重みを読み込めません"),
    };
    println!(
        "initial loss: train={:.4} holdout={:.4}",
        network.mean_loss(&train),
        network.mean_loss(&holdout)
    );
    let mut tracker = BestTracker::new();
    for epoch in 0..epochs {
        let lr = lr0 * 0.85f64.powi(epoch as i32);
        shuffle(&mut train, &mut rng);
        network.train_epoch(&train, lr);
        let holdout_loss = network.mean_loss(&holdout);
        println!(
            "epoch {}/{} (lr={:.3}): train={:.4} holdout={:.4}",
            epoch + 1,
            epochs,
            lr,
            network.mean_loss(&train),
            holdout_loss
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
