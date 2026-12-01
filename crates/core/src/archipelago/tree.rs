//! The skill tree of an Archipelago slot: every item of the own game, unlocked or not, hung
//! under whoever unlocks it for us; and the other way round, what the own world still holds
//! for everybody else. Built from what the server tells a slot (received items, hints and the
//! own locations), so it shows real relations, not guesses.
use super::client::State;

/// Who unlocks an item (or, the other way round, who an item of the own world is for).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Holder {
    /// Given at the start of the game.
    Start,
    /// Lies in the own world: the own play unlocks it.
    Me,
    /// Another player of the room, by slot name.
    Player(String),
    /// Nobody knows yet: no hint, and not in the own world.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LeafState {
    /// Received (or, the other way round, sent off).
    Unlocked,
    /// Known where it lies, not found yet.
    Known,
    /// Not known where it lies.
    Locked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    pub item: String,
    /// Bit flags as the server sends them: 1 progression, 2 useful, 4 trap (0 when unknown).
    pub flags: i64,
    pub state: LeafState,
    /// Where it lies or was found, when known.
    pub location: String,
    /// Id of the location in the own world, for the other direction.
    pub location_id: Option<i64>,
    /// How many of it (an item can come more than once).
    pub count: usize,
    /// HintStatus of a hint for it (0 without one): 10 no priority, 20 avoid, 30 priority.
    pub hint_status: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub holder: Holder,
    /// The holder's game, where known.
    pub game: String,
    pub leaves: Vec<Leaf>,
}

impl Branch {
    pub fn unlocked(&self) -> usize {
        self.leaves.iter().filter(|l| l.state == LeafState::Unlocked).count()
    }
    pub fn open(&self) -> usize {
        self.leaves.len() - self.unlocked()
    }
}

fn holder_rank(h: &Holder) -> u8 {
    match h {
        Holder::Start => 0,
        Holder::Me => 1,
        Holder::Player(_) => 2,
        Holder::Unknown => 3,
    }
}

/// Order inside a branch: what matters most first, and what is still to come before what is done.
fn leaf_order(l: &Leaf) -> (u8, u8, std::cmp::Reverse<i64>, String) {
    let kind = if l.flags & 1 != 0 { 0 } else if l.flags & 2 != 0 { 1 } else if l.flags & 4 != 0 { 3 } else { 2 };
    let state = match l.state {
        LeafState::Known => 0,
        LeafState::Locked => 1,
        LeafState::Unlocked => 2,
    };
    (state, kind, std::cmp::Reverse(l.hint_status), l.item.to_lowercase())
}

fn finish(mut branches: Vec<Branch>) -> Vec<Branch> {
    for b in &mut branches {
        b.leaves.sort_by_key(leaf_order);
    }
    branches.retain(|b| !b.leaves.is_empty());
    // fixed places for the start, the own world and the unknown; players with most first
    branches.sort_by(|a, b| holder_rank(&a.holder).cmp(&holder_rank(&b.holder)).then(b.leaves.len().cmp(&a.leaves.len())).then(a.holder.cmp(&b.holder)));
    branches
}

fn game_of(st: &State, name: &str) -> String {
    st.players.iter().find(|p| p.name == name).map(|p| p.game.clone()).unwrap_or_default()
}

fn branch<'a>(branches: &'a mut Vec<Branch>, holder: Holder, game: impl FnOnce() -> String) -> &'a mut Branch {
    match branches.iter().position(|b| b.holder == holder) {
        Some(i) => &mut branches[i],
        None => {
            branches.push(Branch { holder, game: game(), leaves: vec![] });
            branches.last_mut().unwrap()
        }
    }
}

/// What the own slot needs: every item of its game, under who unlocks it.
pub fn needs(st: &State) -> Vec<Branch> {
    let me = st.players.iter().find(|p| p.me).map(|p| p.name.clone()).unwrap_or_default();
    let mut branches: Vec<Branch> = vec![];
    // received: under whoever sent it first
    for it in &st.items {
        let holder = if it.from == "Archipelago" || it.from.is_empty() {
            Holder::Start
        } else if it.from == me {
            Holder::Me
        } else {
            Holder::Player(it.from.clone())
        };
        let already = branches.iter_mut().flat_map(|b| b.leaves.iter_mut()).find(|l| l.item == it.name && l.state == LeafState::Unlocked);
        if let Some(l) = already {
            l.count += 1;
            continue;
        }
        let game = match &holder {
            Holder::Player(n) => game_of(st, n),
            Holder::Me => st.game.clone(),
            _ => String::new(),
        };
        branch(&mut branches, holder, || game).leaves.push(Leaf { item: it.name.clone(), flags: it.flags, state: LeafState::Unlocked, location: it.location.clone(), location_id: None, count: 1, hint_status: 0 });
    }
    let received = |name: &str| st.items.iter().any(|i| i.name == name);
    // still to come: where a hint or the own world says, else unknown
    let mut missing: Vec<&String> = st.item_names.iter().filter(|n| !received(n)).collect();
    // items hinted for us that the game's list does not name (other spellings) still count
    for h in st.hints.iter().filter(|h| h.for_me && !h.found) {
        if !received(&h.item) && !missing.contains(&&h.item) {
            missing.push(&h.item);
        }
    }
    for name in missing {
        let hint = st.hints.iter().filter(|h| h.for_me && !h.found && &h.item == name).max_by_key(|h| h.status);
        let own = st.world.iter().find(|w| w.mine && !w.checked && &w.item == name);
        let (holder, location, location_id, flags, status) = match (hint, own) {
            (Some(h), _) if !h.in_my_world => (Holder::Player(h.finding.clone()), h.location.clone(), None, h.flags, h.status),
            (h, Some(w)) => (Holder::Me, w.location.clone(), Some(w.location_id), w.flags, h.map(|h| h.status).unwrap_or(0)),
            (Some(h), None) => (Holder::Me, h.location.clone(), None, h.flags, h.status),
            (None, None) => (Holder::Unknown, String::new(), None, 0, 0),
        };
        let state = if holder == Holder::Unknown { LeafState::Locked } else { LeafState::Known };
        let game = match &holder {
            Holder::Player(n) => game_of(st, n),
            Holder::Me => st.game.clone(),
            _ => String::new(),
        };
        branch(&mut branches, holder, || game).leaves.push(Leaf { item: name.clone(), flags, state, location, location_id, count: 1, hint_status: status });
    }
    finish(branches)
}

/// Who waits on the own world: every item it holds for another player, under that player.
/// Sent off counts as unlocked; asked for with a hint carries the hint's status.
pub fn waits(st: &State) -> Vec<Branch> {
    let mut branches: Vec<Branch> = vec![];
    for w in st.world.iter().filter(|w| !w.mine) {
        let status = st.hints.iter().filter(|h| h.in_my_world && !h.for_me && h.receiving == w.receiver && h.item == w.item && h.location == w.location).map(|h| h.status).max().unwrap_or(0);
        let state = if w.checked { LeafState::Unlocked } else if status > 0 { LeafState::Known } else { LeafState::Locked };
        let game = w.receiver_game.clone();
        branch(&mut branches, Holder::Player(w.receiver.clone()), || game).leaves.push(Leaf {
            item: w.item.clone(),
            flags: w.flags,
            state,
            location: w.location.clone(),
            location_id: Some(w.location_id),
            count: 1,
            hint_status: status,
        });
    }
    finish(branches)
}

#[cfg(test)]
#[path = "../tests/archipelago_tree.rs"]
mod tests;
