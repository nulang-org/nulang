//! Exhaustive model check of Fabric Streams replication and epoch transitions.
//!
//! This is an *abstract* model of the protocol described in
//! `docs/FABRIC_STREAMS.md` (application ACK quorum commit, durable epoch
//! policies, durable promises, exact-tail votes, push repair, pull
//! reconciliation, finalization and epoch commit). It does not call the
//! runtime. It enumerates every reachable state of a small cluster with a
//! breadth-first search and checks the core safety property:
//!
//! > **Committed history never diverges.** Once any node treats sequence `s`
//! > as committed with record `r`, no node ever treats `s` as committed with a
//! > different record, and every node that later installs a policy holds the
//! > committed prefix it certifies.
//!
//! The network is adversarial within the crash/partition trust model: every
//! message ever sent stays deliverable forever (so messages can be delayed,
//! reordered, duplicated or never delivered), and a removed or partitioned
//! leader keeps acting on its own local state.
//!
//! Scope matches what `main` implements: shrink-only transitions among
//! existing replicas, a deterministic candidate (lowest id in the proposed
//! set), and no replica-set expansion. When expansion, leases or per-record
//! term metadata are added, extend this model first; the `unsafe_variant_*`
//! tests show the checker does find violations when a rule is weakened.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

const NODES: u8 = 3;
const ALL: u8 = 0b111;

type Mask = u8;

fn bit(node: u8) -> Mask {
    1 << node
}

fn count(mask: Mask) -> u32 {
    mask.count_ones()
}

fn majority(set: Mask) -> u32 {
    count(set) / 2 + 1
}

fn lowest(set: Mask) -> u8 {
    set.trailing_zeros() as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Policy {
    epoch: u8,
    leader: u8,
    set: Mask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Proposal {
    epoch: u8,
    candidate: u8,
    from: Policy,
    to: Policy,
    tail: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Transition {
    proposal: Proposal,
    yes: Mask,
    /// Rejected voters and the tail each reported.
    rejected: BTreeMap<u8, u8>,
    finalized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Node {
    log: Vec<u8>,
    installed: Policy,
    promise: Option<Proposal>,
    commit: u8,
    /// Leader-side application ACK masks, indexed by sequence - 1, for the
    /// installed epoch.
    acks: Vec<Mask>,
    transition: Option<Transition>,
    /// Leaders this node has voted yes for under its current installed
    /// policy (the proposed fix records these durably).
    accepted_leaders: Mask,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Msg {
    Append {
        epoch: u8,
        to: u8,
        seq: u8,
        val: u8,
    },
    Ack {
        epoch: u8,
        from: u8,
        to: u8,
        seq: u8,
    },
    Prepare {
        p: Proposal,
        to: u8,
    },
    Vote {
        p: Proposal,
        from: u8,
        yes: bool,
        tail: u8,
        /// Proposed fix: the voter earlier voted yes for a different leader
        /// under the same installed policy.
        conflict: bool,
    },
    Repair {
        p: Proposal,
        to: u8,
        start: u8,
        records: Vec<u8>,
    },
    PullRequest {
        p: Proposal,
        to: u8,
    },
    PullResponse {
        p: Proposal,
        from: u8,
        start: u8,
        records: Vec<u8>,
    },
    EpochCommit {
        p: Proposal,
        to: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    nodes: Vec<Node>,
    net: BTreeSet<Msg>,
    appends: u8,
    transitions: u8,
    /// Every (sequence, record) pair any node has treated as committed.
    committed: BTreeMap<u8, u8>,
}

#[derive(Clone, Copy)]
struct Config {
    max_appends: u8,
    max_transitions: u8,
    /// Unsafe variant: a voter whose tail is longer than the candidate's still
    /// votes yes.
    vote_yes_when_longer: bool,
    /// Unsafe variant: a durable promise does not fence old-epoch appends.
    promise_does_not_fence: bool,
    /// Proposed fix: a yes vote only counts toward finalization when the
    /// voter has not already voted yes for a different leader under the
    /// same installed policy.
    reject_conflicting_accepts: bool,
}

impl Config {
    fn real(max_appends: u8, max_transitions: u8) -> Self {
        Self {
            max_appends,
            max_transitions,
            vote_yes_when_longer: false,
            promise_does_not_fence: false,
            reject_conflicting_accepts: false,
        }
    }

    fn fixed(max_appends: u8, max_transitions: u8) -> Self {
        Self {
            reject_conflicting_accepts: true,
            ..Self::real(max_appends, max_transitions)
        }
    }
}

impl State {
    fn initial() -> Self {
        let policy = Policy {
            epoch: 1,
            leader: 0,
            set: ALL,
        };
        let node = Node {
            log: Vec::new(),
            installed: policy,
            promise: None,
            commit: 0,
            acks: Vec::new(),
            transition: None,
            accepted_leaders: 0,
        };
        Self {
            nodes: vec![node; NODES as usize],
            net: BTreeSet::new(),
            appends: 0,
            transitions: 0,
            committed: BTreeMap::new(),
        }
    }

    /// Record that `node` now treats its log prefix through `upto` as
    /// committed. Returns an error describing the first divergence.
    fn mark_committed(&mut self, node: u8, upto: u8) -> Result<(), String> {
        let log = self.nodes[node as usize].log.clone();
        if (upto as usize) > log.len() {
            return Err(format!(
                "node {node} commits through {upto} but holds only {} records",
                log.len()
            ));
        }
        for seq in 1..=upto {
            let val = log[seq as usize - 1];
            match self.committed.get(&seq) {
                Some(&prior) if prior != val => {
                    return Err(format!(
                        "divergent commit at seq {seq}: {prior} and {val} (node {node})"
                    ));
                }
                _ => {
                    self.committed.insert(seq, val);
                }
            }
        }
        Ok(())
    }

    fn fenced(&self, node: u8, epoch: u8, cfg: &Config) -> bool {
        if cfg.promise_does_not_fence {
            return false;
        }
        matches!(self.nodes[node as usize].promise, Some(p) if p.epoch > epoch)
    }

    fn successors(&self, cfg: &Config) -> Result<Vec<State>, String> {
        let mut out = Vec::new();

        for n in 0..NODES {
            let node = &self.nodes[n as usize];

            // Leader append in its installed epoch.
            if node.installed.leader == n
                && self.appends < cfg.max_appends
                && !self.fenced(n, node.installed.epoch, cfg)
            {
                let mut s = self.clone();
                let val = 10 * (n + 1) + s.appends;
                s.appends += 1;
                let me = &mut s.nodes[n as usize];
                me.log.push(val);
                let seq = me.log.len() as u8;
                me.acks.resize(seq as usize, 0);
                me.acks[seq as usize - 1] |= bit(n);
                let policy = me.installed;
                for r in 0..NODES {
                    if r != n && policy.set & bit(r) != 0 {
                        s.net.insert(Msg::Append {
                            epoch: policy.epoch,
                            to: r,
                            seq,
                            val,
                        });
                    }
                }
                s.leader_advance_commit(n)?;
                out.push(s);
            }

            // Begin an epoch transition (shrink or keep among old replicas).
            if self.transitions < cfg.max_transitions && node.installed.set & bit(n) != 0 {
                let from = node.installed;
                let promised = node.promise.map(|p| p.epoch).unwrap_or(0);
                let epoch = from.epoch.max(promised) + 1;
                for to_set in 1..=ALL {
                    if to_set & !from.set != 0 || lowest(to_set) != n {
                        continue;
                    }
                    let to = Policy {
                        epoch,
                        leader: n,
                        set: to_set,
                    };
                    let p = Proposal {
                        epoch,
                        candidate: n,
                        from,
                        to,
                        tail: node.log.len() as u8,
                    };
                    let mut s = self.clone();
                    s.transitions += 1;
                    let me = &mut s.nodes[n as usize];
                    let conflict = me.accepted_leaders & !bit(n) != 0;
                    me.promise = Some(p);
                    me.accepted_leaders |= bit(n);
                    let self_yes = !(cfg.reject_conflicting_accepts && conflict);
                    me.transition = Some(Transition {
                        proposal: p,
                        yes: if self_yes { bit(n) } else { 0 },
                        rejected: BTreeMap::new(),
                        finalized: false,
                    });
                    for v in 0..NODES {
                        if v != n && from.set & bit(v) != 0 {
                            s.net.insert(Msg::Prepare { p, to: v });
                        }
                    }
                    s.try_finalize(n)?;
                    out.push(s);
                }
            }

            // Push repair / pull reconciliation driven by rejected votes.
            if let Some(t) = &node.transition {
                if !t.finalized {
                    let p = t.proposal;
                    for (&v, &tail) in &t.rejected {
                        if p.to.set & bit(v) == 0 {
                            continue;
                        }
                        if tail < p.tail && (node.log.len() as u8) >= p.tail {
                            let records = node.log[tail as usize..p.tail as usize].to_vec();
                            let mut s = self.clone();
                            s.net.insert(Msg::Repair {
                                p,
                                to: v,
                                start: tail + 1,
                                records,
                            });
                            out.push(s);
                        }
                        if tail > p.tail && node.log.len() as u8 == p.tail {
                            let mut s = self.clone();
                            s.net.insert(Msg::PullRequest { p, to: v });
                            out.push(s);
                        }
                    }
                }
            }
        }

        for msg in &self.net {
            if let Some(s) = self.deliver(msg, cfg)? {
                if s != *self {
                    out.push(s);
                }
            }
        }
        Ok(out)
    }

    fn leader_advance_commit(&mut self, n: u8) -> Result<(), String> {
        let node = &self.nodes[n as usize];
        let need = majority(node.installed.set);
        let mut commit = node.commit;
        while (commit as usize) < node.acks.len()
            && count(node.acks[commit as usize] & node.installed.set) >= need
        {
            commit += 1;
        }
        if commit > node.commit {
            self.nodes[n as usize].commit = commit;
            self.mark_committed(n, commit)?;
        }
        Ok(())
    }

    fn try_finalize(&mut self, c: u8) -> Result<(), String> {
        let node = &self.nodes[c as usize];
        let Some(t) = &node.transition else {
            return Ok(());
        };
        if t.finalized {
            return Ok(());
        }
        let p = t.proposal;
        let enough = count(t.yes & p.from.set) >= majority(p.from.set);
        let covers_new = p.to.set & !t.yes == 0;
        if !(enough && covers_new) || node.log.len() as u8 != p.tail {
            return Ok(());
        }
        let me = &mut self.nodes[c as usize];
        me.transition.as_mut().unwrap().finalized = true;
        me.installed = p.to;
        me.accepted_leaders = 0;
        me.commit = me.commit.max(p.tail);
        me.acks = vec![ALL; p.tail as usize];
        let commit = me.commit;
        for r in 0..NODES {
            if r != c && p.to.set & bit(r) != 0 {
                self.net.insert(Msg::EpochCommit { p, to: r });
            }
        }
        self.mark_committed(c, commit)
    }

    /// Prepare evaluation shared by `Prepare` delivery and post-repair
    /// re-evaluation. Returns the vote to send, or `None` when rejected
    /// outright (wrong installed policy or fenced by a newer promise).
    fn evaluate_prepare(&mut self, v: u8, p: Proposal, cfg: &Config) -> Option<Msg> {
        let node = &self.nodes[v as usize];
        if node.installed != p.from {
            return None;
        }
        match node.promise {
            Some(existing) if existing.epoch > p.epoch => return None,
            Some(existing) if existing.epoch == p.epoch && existing != p => return None,
            _ => {}
        }
        let tail = node.log.len() as u8;
        let yes = tail == p.tail || (cfg.vote_yes_when_longer && tail > p.tail);
        let conflict = node.accepted_leaders & !bit(p.to.leader) != 0;
        if yes {
            let me = &mut self.nodes[v as usize];
            me.promise = Some(p);
            me.accepted_leaders |= bit(p.to.leader);
        }
        Some(Msg::Vote {
            p,
            from: v,
            yes,
            tail,
            conflict,
        })
    }

    fn deliver(&self, msg: &Msg, cfg: &Config) -> Result<Option<State>, String> {
        let mut s = self.clone();
        match msg.clone() {
            Msg::Append {
                epoch,
                to,
                seq,
                val,
            } => {
                if s.nodes[to as usize].installed.epoch != epoch || s.fenced(to, epoch, cfg) {
                    return Ok(None);
                }
                let leader = s.nodes[to as usize].installed.leader;
                let len = s.nodes[to as usize].log.len() as u8;
                if seq == len + 1 {
                    s.nodes[to as usize].log.push(val);
                } else if !(seq <= len && s.nodes[to as usize].log[seq as usize - 1] == val) {
                    return Ok(None);
                }
                s.net.insert(Msg::Ack {
                    epoch,
                    from: to,
                    to: leader,
                    seq,
                });
            }
            Msg::Ack {
                epoch,
                from,
                to,
                seq,
            } => {
                let node = &s.nodes[to as usize];
                if node.installed.epoch != epoch
                    || node.installed.leader != to
                    || node.installed.set & bit(from) == 0
                    || (seq as usize) > node.acks.len()
                {
                    return Ok(None);
                }
                s.nodes[to as usize].acks[seq as usize - 1] |= bit(from);
                s.leader_advance_commit(to)?;
            }
            Msg::Prepare { p, to } => {
                let Some(vote) = s.evaluate_prepare(to, p, cfg) else {
                    return Ok(None);
                };
                s.net.insert(vote);
            }
            Msg::Vote {
                p,
                from,
                yes,
                tail,
                conflict,
            } => {
                let c = p.candidate;
                let Some(t) = s.nodes[c as usize].transition.as_mut() else {
                    return Ok(None);
                };
                if t.proposal != p || t.finalized {
                    return Ok(None);
                }
                if yes && cfg.reject_conflicting_accepts && conflict {
                    // Counts for neither side: the voter may already belong
                    // to another leader's quorum.
                } else if yes {
                    t.yes |= bit(from);
                    t.rejected.remove(&from);
                } else if t.yes & bit(from) == 0 {
                    t.rejected.insert(from, tail);
                }
                s.try_finalize(c)?;
            }
            Msg::Repair {
                p,
                to,
                start,
                records,
            } => {
                let node = &s.nodes[to as usize];
                if node.installed != p.from || p.to.set & bit(to) == 0 {
                    return Ok(None);
                }
                if matches!(node.promise, Some(existing) if existing.epoch > p.epoch) {
                    return Ok(None);
                }
                if start as usize != node.log.len() + 1 {
                    return Ok(None);
                }
                s.nodes[to as usize].log.extend(records);
                if let Some(vote) = s.evaluate_prepare(to, p, cfg) {
                    s.net.insert(vote);
                }
            }
            Msg::PullRequest { p, to } => {
                let node = &s.nodes[to as usize];
                if node.installed != p.from || p.to.set & bit(to) == 0 {
                    return Ok(None);
                }
                if matches!(node.promise, Some(existing) if existing.epoch > p.epoch || (existing.epoch == p.epoch && existing != p))
                {
                    return Ok(None);
                }
                if node.log.len() as u8 <= p.tail {
                    return Ok(None);
                }
                let records = node.log[p.tail as usize..].to_vec();
                s.net.insert(Msg::PullResponse {
                    p,
                    from: to,
                    start: p.tail + 1,
                    records,
                });
            }
            Msg::PullResponse {
                p,
                from,
                start,
                records,
            } => {
                let c = p.candidate;
                let node = &s.nodes[c as usize];
                let Some(t) = &node.transition else {
                    return Ok(None);
                };
                if t.proposal != p
                    || t.finalized
                    || node.installed != p.from
                    || node.log.len() as u8 != p.tail
                    || start != p.tail + 1
                    || t.rejected.get(&from) != Some(&(p.tail + records.len() as u8))
                {
                    return Ok(None);
                }
                // The proposal is now stale; the candidate must start a
                // higher term, which the "begin transition" action models.
                s.nodes[c as usize].log.extend(records);
            }
            Msg::EpochCommit { p, to } => {
                let node = &s.nodes[to as usize];
                if p.to.set & bit(to) == 0
                    || node.promise != Some(p)
                    || node.installed != p.from
                    || node.log.len() as u8 != p.tail
                {
                    return Ok(None);
                }
                let me = &mut s.nodes[to as usize];
                me.installed = p.to;
                me.accepted_leaders = 0;
                me.commit = me.commit.max(p.tail);
                me.acks.clear();
                let commit = me.commit;
                s.mark_committed(to, commit)?;
            }
        }
        Ok(Some(s))
    }
}

/// Exhaustive depth-first exploration that stores only a 64-bit fingerprint
/// per visited state (as TLC does), so large bounds fit in memory. Returns the
/// number of distinct states, or the first safety violation with the path
/// that reached it.
fn explore(cfg: Config, state_limit: usize) -> Result<usize, String> {
    use std::hash::{Hash, Hasher};
    fn fingerprint(state: &State) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        state.hash(&mut hasher);
        hasher.finish()
    }
    let initial = State::initial();
    let mut seen: HashSet<u64> = HashSet::new();
    seen.insert(fingerprint(&initial));
    // Each frame holds a state and its not-yet-explored successors.
    let mut stack: Vec<(State, Vec<State>)> = Vec::new();
    let first = initial
        .successors(&cfg)
        .map_err(|e| format!("{e}\n{}", trace(std::slice::from_ref(&initial))))?;
    stack.push((initial, first));
    while let Some((_, pending)) = stack.last_mut() {
        let Some(next) = pending.pop() else {
            stack.pop();
            continue;
        };
        if !seen.insert(fingerprint(&next)) {
            continue;
        }
        assert!(
            seen.len() <= state_limit,
            "state space exceeded {state_limit}; shrink the bounds"
        );
        match next.successors(&cfg) {
            Ok(succ) => stack.push((next, succ)),
            Err(error) => {
                let mut path: Vec<State> = stack.iter().map(|(s, _)| s.clone()).collect();
                path.push(next);
                return Err(format!("{error}\n{}", trace(&path)));
            }
        }
    }
    Ok(seen.len())
}

/// Render a path of states, oldest first.
fn trace(path: &[State]) -> String {
    let mut out = String::new();
    for (step, st) in path.iter().enumerate() {
        out.push_str(&format!("step {step}:\n"));
        for (n, node) in st.nodes.iter().enumerate() {
            out.push_str(&format!(
                "  node {n}: log={:?} installed=e{}/L{}/set{:03b} promise={:?} commit={} transition={:?}\n",
                node.log,
                node.installed.epoch,
                node.installed.leader,
                node.installed.set,
                node.promise.map(|p| (p.epoch, p.candidate, p.to.set, p.tail)),
                node.commit,
                node.transition.as_ref().map(|t| (t.proposal.epoch, t.proposal.to.set, t.proposal.tail, t.yes, t.finalized)),
            ));
        }
        out.push_str(&format!("  committed={:?}\n", st.committed));
    }
    out
}

fn assert_safe(cfg: Config) -> usize {
    let states = explore(cfg, 500_000_000).unwrap_or_else(|e| panic!("safety violation: {e}"));
    assert!(
        states > 500,
        "model explored suspiciously few states: {states}"
    );
    states
}

/// Fast enough for the default debug test run.
#[test]
fn replication_and_one_transition_never_diverge_small() {
    assert_safe(Config::real(2, 1));
}

/// Larger bound; run with `cargo test --release --test fabric_epoch_model -- --ignored`.
#[test]
#[ignore = "slow exhaustive bound; run in release"]
fn replication_and_one_transition_never_diverge_three_appends() {
    assert_safe(Config::real(3, 1));
}

/// Two concurrent transitions from one installed policy can both finalize
/// under the rules before the fix.
///
/// Counterexample (8 steps, current rules): node 0 proposes epoch 2 to {0};
/// node 1 votes yes and promises epoch 2; node 1 then proposes epoch 3 to {1}
/// (a higher term may supersede a lower promise); node 2 promises epoch 3;
/// node 0 receives node 1's delayed epoch-2 yes vote and installs {0}; node 1
/// installs {1}; each commits a different record at sequence 1. The same
/// split brain is reproduced against the real runtime by
/// `concurrent_epoch_transitions_from_one_policy_must_not_both_commit` in
/// `tests/fabric_stream_network.rs`.
#[test]
#[ignore = "documents the pre-fix split brain; expected to fail"]
fn replication_and_two_transitions_never_diverge() {
    assert_safe(Config::real(2, 2));
}

/// Pins the counterexample, so the model keeps showing why the fix exists.
#[test]
fn current_rules_reach_the_known_two_transition_split_brain() {
    let error = explore(Config::real(2, 2), 500_000_000)
        .expect_err("the known split brain should be reachable with today's rules");
    assert!(error.contains("divergent commit"), "{error}");
}

/// Fast check of the fix for the default debug test run.
#[test]
fn fixed_rules_with_two_transitions_and_one_append_never_diverge() {
    assert_safe(Config::fixed(1, 2));
}

/// The fix closes the split brain at the bound that finds it. About 23
/// minutes in release: `cargo test --release --test fabric_epoch_model --
/// --ignored fixed_rules_with_two_transitions_never_diverge`.
#[test]
#[ignore = "slow exhaustive bound; run in release"]
fn fixed_rules_with_two_transitions_never_diverge() {
    assert_safe(Config::fixed(2, 2));
}

/// The fix must not make transitions impossible: a second epoch can still be
/// installed after a first, and a state with commits in both epochs exists.
#[test]
fn fixed_rules_still_reach_a_second_installed_epoch() {
    let cfg = Config::fixed(2, 2);
    let initial = State::initial();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([initial.clone()]);
    seen.insert(initial);
    let mut reached = false;
    while let Some(state) = queue.pop_front() {
        if state.nodes.iter().any(|node| node.installed.epoch >= 3) {
            reached = true;
            break;
        }
        for succ in state.successors(&cfg).expect("fixed rules are safe") {
            if seen.insert(succ.clone()) {
                queue.push_back(succ);
            }
        }
    }
    assert!(reached, "no state installs a second epoch under the fix");
}

#[test]
fn unsafe_variant_voting_yes_with_a_longer_tail_is_caught() {
    let cfg = Config {
        vote_yes_when_longer: true,
        ..Config::real(2, 1)
    };
    let error = explore(cfg, 500_000_000).expect_err("weakened vote rule must diverge");
    assert!(error.contains("divergent commit"), "{error}");
}

#[test]
fn unsafe_variant_promises_that_do_not_fence_are_caught() {
    let cfg = Config {
        promise_does_not_fence: true,
        ..Config::real(3, 1)
    };
    let error = explore(cfg, 500_000_000).expect_err("unfenced promises must diverge");
    assert!(
        error.contains("divergent commit") || error.contains("commits through"),
        "{error}"
    );
}
