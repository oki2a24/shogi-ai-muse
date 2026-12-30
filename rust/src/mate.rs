//! df-pnによる詰み探索（解析専用）。
//!
//! 対局探索へは組み込まず、局面が詰みかどうかを証明するための
//! 道具として使う。攻め方は王手になる合法手だけ、受け方は
//! 全合法手で展開する。

use std::collections::HashMap;

use crate::board::Board;

/// 詰み探索の結論。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MateResult {
    /// 詰み。読み筋は攻め方の手から始まり、受け方に合法手が
    /// ない局面で終わる。
    Mate(Vec<u16>),
    /// 詰みなしを証明した。
    NoMate,
    /// ノード上限により結論できない。
    Unknown,
}

/// 詰み探索の結果と、展開したノード数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MateSearchResult {
    pub result: MateResult,
    pub nodes: u64,
}

/// 局面をdf-pnで解く。手番側を攻め方とする。
///
/// `node_limit` は展開するノード数の上限で、超えたら
/// `MateResult::Unknown` を返す。盤面は呼び出し前の状態へ戻す。
pub fn solve_mate(board: &mut Board, node_limit: u64) -> MateSearchResult {
    if node_limit == 0 {
        return MateSearchResult {
            result: MateResult::Unknown,
            nodes: 0,
        };
    }
    let mut solver = Solver {
        attacker: board.turn,
        nodes: 0,
        node_limit,
        tt: HashMap::new(),
        path: Vec::new(),
        unknown: false,
    };
    let root = solver.dfpn(board, INF_PN, INF_PN);
    let result = if solver.unknown {
        MateResult::Unknown
    } else if root.pn == 0 {
        match solver.extract_pv(board) {
            Some(pv) => MateResult::Mate(pv),
            None => MateResult::Unknown,
        }
    } else if root.dn == 0 {
        MateResult::NoMate
    } else {
        MateResult::Unknown
    };
    MateSearchResult {
        result,
        nodes: solver.nodes,
    }
}

/// 深さを区切った詰み判定の結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedMateResult {
    /// ちょうど何手詰めか（奇数）。受け方が最長に抵抗した場合の手数。
    pub mate_in: u32,
    /// `mate_in` 手以内に詰ます初手（王手）の集合。
    /// 1つだけなら唯一解、複数なら余詰め（複数解）がある。
    pub first_moves: Vec<u16>,
    /// 主手順。攻め方は詰みを保ち、受け方は最長に抵抗する1本の手順で、
    /// 長さは `mate_in` と一致する。
    pub principal_variation: Vec<u16>,
}

/// 深さを区切って詰みを判定する。手番側を攻め方とする。
///
/// `max_depth` 手以内（奇数手）に詰む場合、その中で最小の手数
/// （＝ちょうど何手詰めか）と、詰ます初手の集合、主手順を返す。
/// 詰まなければ `None`。攻め方は王手になる合法手だけ、受け方は
/// 全合法手で展開し、無駄合（詰みを遅らせるだけの合駒）の除外は
/// しない。盤面は呼び出し前の状態へ戻す。
///
/// df-pn（`solve_mate`）との違いは、手数を厳密に確定できることと、
/// 初手の集合（唯一解かどうか）が得られることである。逆に深さの
/// 上限を超える詰みは判定できない。
pub fn solve_mate_bounded(board: &mut Board, max_depth: u32) -> Option<BoundedMateResult> {
    let mut solver = BoundedSolver {
        attacker: board.turn,
        memo: HashMap::new(),
    };
    let checking = solver.checking_moves(board);
    if checking.is_empty() {
        return None;
    }
    let mut depth = 1;
    while depth <= max_depth {
        let first_moves: Vec<u16> = checking
            .iter()
            .copied()
            .filter(|&m| {
                board.make_move(m);
                let mates = solver.mate_within(board, depth - 1);
                board.unmake_move();
                mates
            })
            .collect();
        if !first_moves.is_empty() {
            let principal_variation = solver.principal_variation(board, depth);
            return Some(BoundedMateResult {
                mate_in: depth,
                first_moves,
                principal_variation,
            });
        }
        depth += 2;
    }
    None
}

/// 深さ区切り判定の作業状態。局面と残り深さの組で結果を覚える。
struct BoundedSolver {
    attacker: i8,
    memo: HashMap<(u64, u32), bool>,
}

impl BoundedSolver {
    /// 王手になる合法手だけを列挙する。
    fn checking_moves(&self, board: &mut Board) -> Vec<u16> {
        board
            .legal_moves()
            .into_iter()
            .filter(|&m| {
                board.make_move(m);
                let gives_check = board.in_check(-self.attacker);
                board.unmake_move();
                gives_check
            })
            .collect()
    }

    /// 残り `depth` 手以内に詰むか。攻め方の手番では王手のどれかで
    /// 詰めば真、受け方の手番では全応手で詰む場合だけ真である。
    /// 受け方に合法手がなければ詰んでいるので真を返す。
    fn mate_within(&mut self, board: &mut Board, depth: u32) -> bool {
        if depth == 0 {
            // 受け方に合法手がなければ、残り手数が0でも詰んでいる。
            return board.turn != self.attacker && board.legal_moves().is_empty();
        }
        let key = (board.hash, depth);
        if let Some(&cached) = self.memo.get(&key) {
            return cached;
        }
        let result = if board.turn == self.attacker {
            self.checking_moves(board).into_iter().any(|m| {
                board.make_move(m);
                let mates = self.mate_within(board, depth - 1);
                board.unmake_move();
                mates
            })
        } else {
            // 受け方の応手は全合法手。王手を受けていない局面が
            // 渡されることは通常ないが、その場合も全合法手で判定する。
            board.legal_moves().into_iter().all(|m| {
                board.make_move(m);
                let mates = self.mate_within(board, depth - 1);
                board.unmake_move();
                mates
            })
        };
        self.memo.insert(key, result);
        result
    }

    /// 主手順を取り出す。攻め方は残り手数以内に詰ます手を選び、
    /// 受け方は手順が最も長くなる応手を選ぶ。
    fn principal_variation(&mut self, board: &mut Board, depth: u32) -> Vec<u16> {
        if depth == 0 || (board.turn != self.attacker && board.legal_moves().is_empty()) {
            return Vec::new();
        }
        if board.turn == self.attacker {
            for m in self.checking_moves(board) {
                board.make_move(m);
                let mates = self.mate_within(board, depth - 1);
                if mates {
                    let mut pv = vec![m];
                    pv.extend(self.principal_variation(board, depth - 1));
                    board.unmake_move();
                    return pv;
                }
                board.unmake_move();
            }
            Vec::new()
        } else {
            let mut best: Vec<u16> = Vec::new();
            for m in board.legal_moves() {
                board.make_move(m);
                let mut pv = vec![m];
                pv.extend(self.principal_variation(board, depth - 1));
                board.unmake_move();
                if pv.len() > best.len() {
                    best = pv;
                }
            }
            best
        }
    }
}

/// proof/disproof numberの上限。合計がこれを超えたら丸める。
const INF_PN: u32 = 1_000_000_000;

#[derive(Clone, Copy)]
struct Entry {
    pn: u32,
    dn: u32,
}

#[derive(Clone, Copy)]
struct NodeValue {
    pn: u32,
    dn: u32,
    /// 経路上の局面繰り返しを攻め方失敗として扱った部分を含むか。
    /// 含む値は経路に依存するため、表へ保存しない。
    tainted: bool,
}

struct Solver {
    attacker: i8,
    nodes: u64,
    node_limit: u64,
    tt: HashMap<u64, Entry>,
    path: Vec<u64>,
    unknown: bool,
}

impl Solver {
    /// その局面で展開する手。攻め方は王手になる合法手だけ、
    /// 受け方は全合法手である。
    fn node_moves(&mut self, board: &mut Board) -> Vec<u16> {
        let legal = board.legal_moves();
        if board.turn != self.attacker {
            return legal;
        }
        let mut checking: Vec<((i32, usize), u16)> = legal
            .into_iter()
            .filter_map(|m| {
                board.make_move(m);
                let gives_check = board.in_check(-self.attacker);
                let replies = if gives_check {
                    board.legal_moves().len()
                } else {
                    usize::MAX
                };
                if gives_check {
                    // 子節点の初期値を表へ残す。応手数そのものをpnに
                    // すると、応手1つだが詰まない王手を優先してしまう
                    // ため、pnは1にそろえて並び順で誘導する。
                    self.tt.entry(board.hash).or_insert(Entry { pn: 1, dn: 1 });
                }
                board.unmake_move();
                gives_check.then_some((
                    (if crate::board::move_is_drop(m) { 0 } else { 1 }, replies),
                    m,
                ))
            })
            .collect();
        checking.sort_by_key(|&(key, _)| key);
        checking.into_iter().map(|(_, m)| m).collect()
    }

    fn store(&mut self, hash: u64, value: NodeValue) -> NodeValue {
        if !value.tainted {
            self.tt.insert(
                hash,
                Entry {
                    pn: value.pn,
                    dn: value.dn,
                },
            );
        }
        value
    }

    /// 閾値付きdf-pn。pnが閾値以上、dnが閾値以上、または
    /// どちらかが0になるまで、最も有望な子を深さ優先で展開する。
    fn dfpn(&mut self, board: &mut Board, pn_threshold: u32, dn_threshold: u32) -> NodeValue {
        if self.unknown {
            return NodeValue {
                pn: 1,
                dn: 1,
                tainted: false,
            };
        }
        if self.path.contains(&board.hash) {
            return NodeValue {
                pn: INF_PN,
                dn: 0,
                tainted: true,
            };
        }
        if let Some(entry) = self.tt.get(&board.hash) {
            let value = NodeValue {
                pn: entry.pn,
                dn: entry.dn,
                tainted: false,
            };
            if value.pn == 0
                || value.dn == 0
                || value.pn >= pn_threshold
                || value.dn >= dn_threshold
            {
                return value;
            }
        }
        if self.nodes >= self.node_limit {
            self.unknown = true;
            return NodeValue {
                pn: 1,
                dn: 1,
                tainted: false,
            };
        }
        self.nodes += 1;
        let hash = board.hash;
        let attacker_node = board.turn == self.attacker;
        let moves = self.node_moves(board);
        if moves.is_empty() {
            // 受け方に合法手がなければ詰み、攻め方に王手がなければ
            // 詰みなしである。
            let value = if attacker_node {
                NodeValue {
                    pn: INF_PN,
                    dn: 0,
                    tainted: false,
                }
            } else {
                NodeValue {
                    pn: 0,
                    dn: INF_PN,
                    tainted: false,
                }
            };
            return self.store(hash, value);
        }
        if !attacker_node && !board.in_check(board.turn) {
            // 王手でない局面を受け方として渡されることは通常ないが、
            // その場合は詰み筋ではないとして扱う。
            return self.store(
                hash,
                NodeValue {
                    pn: INF_PN,
                    dn: 0,
                    tainted: false,
                },
            );
        }

        self.path.push(hash);
        let mut child_values: Vec<NodeValue> = Vec::with_capacity(moves.len());
        for &m in &moves {
            board.make_move(m);
            let value = if self.path.contains(&board.hash) {
                NodeValue {
                    pn: INF_PN,
                    dn: 0,
                    tainted: true,
                }
            } else if let Some(entry) = self.tt.get(&board.hash) {
                NodeValue {
                    pn: entry.pn,
                    dn: entry.dn,
                    tainted: false,
                }
            } else {
                NodeValue {
                    pn: 1,
                    dn: 1,
                    tainted: false,
                }
            };
            board.unmake_move();
            child_values.push(value);
        }

        let value = loop {
            let (pn, dn) = combine(attacker_node, &child_values);
            if pn == 0 || dn == 0 || pn >= pn_threshold || dn >= dn_threshold {
                break NodeValue {
                    pn,
                    dn,
                    tainted: child_values.iter().any(|v| v.tainted),
                };
            }
            let selected = select_child(attacker_node, &child_values);
            let child = child_values[selected];
            let (child_pn_threshold, child_dn_threshold) = if attacker_node {
                // OR節点: pnは最小値、dnは合計。pn閾値は2番目に
                // 小さい子のpn+1で止め、dn閾値は選んだ子以外の
                // dn合計を差し引いた分まで許す。
                let second_pn = second_best(&child_values, selected, true);
                let pn_th = pn_threshold.min(second_pn.saturating_add(1));
                let dn_th = if dn_threshold >= INF_PN {
                    INF_PN
                } else {
                    (dn_threshold as u64 - (dn as u64 - child.dn as u64)) as u32
                };
                (pn_th, dn_th)
            } else {
                // AND節点: pnは合計、dnは最小値。対称に閾値を付ける。
                let second_dn = second_best(&child_values, selected, false);
                let dn_th = dn_threshold.min(second_dn.saturating_add(1));
                let pn_th = if pn_threshold >= INF_PN {
                    INF_PN
                } else {
                    (pn_threshold as u64 - (pn as u64 - child.pn as u64)) as u32
                };
                (pn_th, dn_th)
            };
            board.make_move(moves[selected]);
            let child_value = self.dfpn(board, child_pn_threshold, child_dn_threshold);
            board.unmake_move();
            if self.unknown {
                break NodeValue {
                    pn: 1,
                    dn: 1,
                    tainted: false,
                };
            }
            child_values[selected] = child_value;
        };
        self.path.pop();
        if self.unknown {
            return value;
        }
        self.store(hash, value)
    }

    /// 証明済みの表を辿って読み筋を取り出す。受け方は、証明済みの
    /// 応手のうち1つを示す（全応手の証明は表の側にある）。
    fn extract_pv(&self, board: &Board) -> Option<Vec<u16>> {
        let mut pos = board.clone();
        let mut pv = Vec::new();
        loop {
            if pv.len() > 10_000 {
                return None;
            }
            let legal = pos.legal_moves();
            if pos.turn != self.attacker && legal.is_empty() {
                return Some(pv);
            }
            let moves = if pos.turn == self.attacker {
                legal
                    .into_iter()
                    .filter(|&m| {
                        pos.make_move(m);
                        let gives_check = pos.in_check(-self.attacker);
                        pos.unmake_move();
                        gives_check
                    })
                    .collect::<Vec<_>>()
            } else {
                legal
            };
            let mut chosen = None;
            for m in moves {
                pos.make_move(m);
                let proven = self.tt.get(&pos.hash).is_some_and(|e| e.pn == 0);
                pos.unmake_move();
                if proven {
                    chosen = Some(m);
                    break;
                }
            }
            let m = chosen?;
            pv.push(m);
            pos.make_move(m);
        }
    }
}

/// 子のpn/dnから節点のpn/dnを合成する。攻め方（OR）は
/// pn最小・dn合計、受け方（AND）はpn合計・dn最小である。
fn combine(attacker_node: bool, children: &[NodeValue]) -> (u32, u32) {
    if attacker_node {
        let pn = children.iter().map(|v| v.pn).min().unwrap_or(INF_PN);
        let dn = children
            .iter()
            .fold(0u64, |acc, v| acc + v.dn as u64)
            .min(INF_PN as u64) as u32;
        (pn, dn)
    } else {
        let pn = children
            .iter()
            .fold(0u64, |acc, v| acc + v.pn as u64)
            .min(INF_PN as u64) as u32;
        let dn = children.iter().map(|v| v.dn).min().unwrap_or(INF_PN);
        (pn, dn)
    }
}

/// 選んだ子を除いた中で、攻め方なら2番目に小さいpn、
/// 受け方なら2番目に小さいdnを返す。子が1つだけなら上限を返す。
fn second_best(children: &[NodeValue], selected: usize, attacker_node: bool) -> u32 {
    children
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != selected)
        .map(|(_, v)| if attacker_node { v.pn } else { v.dn })
        .min()
        .unwrap_or(INF_PN)
}

/// 次に展開する子を選ぶ。攻め方はpn最小、受け方はdn最小の子である。
fn select_child(attacker_node: bool, children: &[NodeValue]) -> usize {
    children
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| {
            if attacker_node {
                (v.pn, v.dn)
            } else {
                (v.dn, v.pn)
            }
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::move_to_usi;

    // why: 1手詰みを証明し、読み筋と盤面復元が正しいことは、
    // 解析用詰み探索の最小の契約である。
    #[test]
    fn solves_mate_in_one_and_restores_board() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1");
        let before = board.to_sfen();
        let solved = solve_mate(&mut board, 10_000);
        assert_eq!(board.to_sfen(), before);
        match solved.result {
            MateResult::Mate(pv) => {
                assert_eq!(pv.len(), 1);
                assert_eq!(move_to_usi(pv[0]), "G*5b");
            }
            other => panic!("詰みを証明できない: {other:?}"),
        }
    }

    // why: 受け方の全応手を展開しなければ3手詰みは証明できない。
    // 読み筋の各手が合法で、攻め方が王手を続け、最後は受け方に
    // 合法手がないことを直接確かめる。
    #[test]
    fn solves_mate_in_three_with_legal_checking_pv() {
        let mut board = Board::from_sfen("4k4/9/3R5/9/5N1P1/9/9/9/4K4 b G 1");
        let attacker = board.turn;
        let solved = solve_mate(&mut board, 100_000);
        let MateResult::Mate(pv) = solved.result else {
            panic!("3手詰みを証明できない: {:?}", solved.result);
        };
        assert_eq!(pv.len(), 3);
        for (i, m) in pv.iter().enumerate() {
            assert!(board.legal_moves().contains(m), "読み筋が非法手: {pv:?}");
            board.make_move(*m);
            if i % 2 == 0 {
                assert!(board.in_check(-attacker), "攻め方の手が王手でない: {pv:?}");
            }
        }
        assert!(board.legal_moves().is_empty());
    }

    // why: 王手になる手がなければ詰みなしを証明できる。
    // 「不明」と取り違えると解析で詰み逃しと未判定を区別できない。
    #[test]
    fn proves_no_mate_without_checking_moves() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b - 1");
        let solved = solve_mate(&mut board, 10_000);
        assert_eq!(solved.result, MateResult::NoMate);
    }

    // why: 支えのない金打ちは玉に取られ、他の王手も逃げられるため
    // 詰みなしである。受け方の応手をすべて調べた証明になっているかを見る。
    #[test]
    fn proves_no_mate_when_king_can_capture_or_escape() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1");
        let solved = solve_mate(&mut board, 100_000);
        assert_eq!(solved.result, MateResult::NoMate);
    }

    // why: 深さ区切り判定は「ちょうど1手詰め」と詰ます初手の集合を
    // 返す契約である。問題化では唯一解かどうかが要るため、初手が
    // 1つだけであることまで固定する。
    #[test]
    fn bounded_mate_in_one_with_unique_first_move() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/8B/9/9/4K4 b G 1");
        let before = board.to_sfen();
        let solved = solve_mate_bounded(&mut board, 5).expect("1手詰めのはず");
        assert_eq!(board.to_sfen(), before);
        assert_eq!(solved.mate_in, 1);
        let first: Vec<String> = solved.first_moves.iter().map(|&m| move_to_usi(m)).collect();
        assert_eq!(first, vec!["G*5b"]);
        assert_eq!(solved.principal_variation.len(), 1);
    }

    // why: 3手詰めを深さ5まで許して判定しても、答えは3手でなければ
    // ならない。「5手以内」ではなく「ちょうど何手か」が問題の手数に
    // なるためである。主手順は最長抵抗で3手になることも固定する。
    #[test]
    fn bounded_mate_in_three_is_exact_even_with_deeper_limit() {
        let mut board = Board::from_sfen("4k4/9/3R5/9/5N1P1/9/9/9/4K4 b G 1");
        assert!(solve_mate_bounded(&mut board, 1).is_none());
        let solved = solve_mate_bounded(&mut board, 5).expect("3手詰めのはず");
        assert_eq!(solved.mate_in, 3);
        assert_eq!(solved.principal_variation.len(), 3);
        assert!(solved.first_moves.contains(&solved.principal_variation[0]));
    }

    // why: 解が2つある局面では、詰ます初手の集合に両方が入らなければ
    // ならない。余詰め（複数解）を問題シートに明記するための材料である。
    // この局面は G*5b（頭金）と R*5b（角に支えられた飛打ち）の
    // どちらでも1手で詰む。
    #[test]
    fn bounded_mate_lists_all_mating_first_moves() {
        let mut board = Board::from_sfen("4k4/3P5/6N2/9/9/8B/9/9/4K4 b GR 1");
        let solved = solve_mate_bounded(&mut board, 5).expect("詰みがあるはず");
        assert_eq!(solved.mate_in, 1);
        let first: Vec<String> = solved.first_moves.iter().map(|&m| move_to_usi(m)).collect();
        assert!(first.contains(&"G*5b".to_string()), "初手集合: {first:?}");
        assert!(first.contains(&"R*5b".to_string()), "初手集合: {first:?}");
        assert_eq!(solved.principal_variation.len(), solved.mate_in as usize);
    }

    // why: 7手詰めは深さ5の上限では返らず、深さ7を許すと
    // ちょうど7手・唯一解として返らなければならない。要が5手詰めを
    // 全問解けたため、7手の見逃しも抽出対象に広げるための契約である。
    // この局面は自前で構成し、df-pn（solve_mate）でも同じ7手の
    // 読み筋で詰みを証明できることを確認済みである。
    #[test]
    fn bounded_mate_in_seven_requires_deeper_limit() {
        let mut board = Board::from_sfen("4k4/1R7/5L3/1G7/9/9/9/9/4K4 b N 1");
        assert!(solve_mate_bounded(&mut board, 5).is_none());
        let solved = solve_mate_bounded(&mut board, 7).expect("7手詰めのはず");
        assert_eq!(solved.mate_in, 7);
        assert_eq!(solved.principal_variation.len(), 7);
        let first: Vec<String> = solved.first_moves.iter().map(|&m| move_to_usi(m)).collect();
        assert_eq!(first, vec!["4c4b+"]);
    }

    // why: 詰みがない局面では深さ5まで読んでも None でなければ
    // ならない。候補でない局面を候補と誤判定しないためである。
    #[test]
    fn bounded_mate_none_when_no_mate() {
        let mut board = Board::from_sfen("4k4/9/9/9/9/9/9/9/4K4 b G 1");
        assert!(solve_mate_bounded(&mut board, 5).is_none());
    }

    // why: 要が後手の局でも抽出するため、後手が攻め方の1手詰めを
    // 判定できることを固定する。
    #[test]
    fn bounded_mate_for_gote_attacker() {
        let mut board = Board::from_sfen("4k4/9/9/8b/9/9/9/9/4K4 w g 1");
        let solved = solve_mate_bounded(&mut board, 5).expect("後手の1手詰めのはず");
        assert_eq!(solved.mate_in, 1);
        assert_eq!(move_to_usi(solved.principal_variation[0]), "G*5h");
    }

    // why: ノード上限に達したら、詰み・詰みなしのどちらとも
    // 言わず不明を返さなければならない。誤った証明は解析を誤らせる。
    #[test]
    fn node_limit_returns_unknown() {
        let mut board = Board::from_sfen("4k4/9/3R5/9/5N1P1/9/9/9/4K4 b G 1");
        let solved = solve_mate(&mut board, 10);
        assert_eq!(solved.result, MateResult::Unknown);
        assert!(solved.nodes <= 10);
    }
}
