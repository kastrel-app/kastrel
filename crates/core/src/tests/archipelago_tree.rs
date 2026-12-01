    use super::*;
    use crate::archipelago::client::{HintView, ItemView, PlayerView, WorldItem};

    fn player(slot: i64, name: &str, game: &str, me: bool) -> PlayerView {
        PlayerView { slot, name: name.into(), game: game.into(), status: 0, me }
    }

    fn state() -> State {
        let mut st = State { game: "Lethal Company".into(), ..Default::default() };
        st.players = vec![player(1, "Justin", "Lethal Company", true), player(2, "Mag", "Hollow Knight", false), player(3, "Ana", "Celeste", false)];
        st.item_names = ["Shovel", "Flashlight", "Jetpack", "Rend", "Dine", "Moon: Titan"].map(String::from).to_vec();
        st.items = vec![
            ItemView { name: "Shovel".into(), flags: 1, from: "Mag".into(), location: "King's Pass".into() },
            ItemView { name: "Flashlight".into(), flags: 2, from: "Archipelago".into(), location: "Server".into() },
            ItemView { name: "Shovel".into(), flags: 1, from: "Ana".into(), location: "Summit".into() },
        ];
        st.hints = vec![
            HintView { receiving: "Justin".into(), finding: "Ana".into(), item: "Jetpack".into(), location: "Forsaken City".into(), entrance: String::new(), found: false, flags: 1, status: 30, for_me: true, in_my_world: false },
            // a hint for Mag's item in my world
            HintView { receiving: "Mag".into(), finding: "Justin".into(), item: "Mantis Claw".into(), location: "Bought: Rend".into(), entrance: String::new(), found: false, flags: 1, status: 30, for_me: false, in_my_world: true },
        ];
        st.world = vec![
            WorldItem { location_id: 10, location: "Bought: Dine".into(), item: "Rend".into(), flags: 1, receiver: "Justin".into(), receiver_game: "Lethal Company".into(), mine: true, checked: false },
            WorldItem { location_id: 11, location: "Bought: Rend".into(), item: "Mantis Claw".into(), flags: 1, receiver: "Mag".into(), receiver_game: "Hollow Knight".into(), mine: false, checked: false },
            WorldItem { location_id: 12, location: "Scrap 1".into(), item: "Geo".into(), flags: 0, receiver: "Mag".into(), receiver_game: "Hollow Knight".into(), mine: false, checked: true },
            WorldItem { location_id: 13, location: "Scrap 2".into(), item: "Strawberry".into(), flags: 0, receiver: "Ana".into(), receiver_game: "Celeste".into(), mine: false, checked: false },
        ];
        st
    }

    fn find<'a>(b: &'a [Branch], h: &Holder) -> &'a Branch {
        b.iter().find(|x| &x.holder == h).unwrap_or_else(|| panic!("no branch {h:?} in {b:#?}"))
    }

    #[test]
    fn needs_hangs_items_under_who_unlocks_them() {
        let b = needs(&state());
        let order: Vec<Holder> = b.iter().map(|x| x.holder.clone()).collect();
        assert_eq!(order[0], Holder::Start);
        assert_eq!(order[1], Holder::Me);
        assert_eq!(*order.last().unwrap(), Holder::Unknown);

        assert_eq!(find(&b, &Holder::Start).leaves[0].item, "Flashlight");
        // a second Shovel counts on the first sender's leaf
        let mag = find(&b, &Holder::Player("Mag".into()));
        assert_eq!((mag.leaves[0].item.as_str(), mag.leaves[0].count, mag.leaves[0].state), ("Shovel", 2, LeafState::Unlocked));
        assert_eq!(mag.game, "Hollow Knight");
        // hinted with another player: known, with the hint's place and priority
        let ana = find(&b, &Holder::Player("Ana".into()));
        let jet = &ana.leaves[0];
        assert_eq!((jet.item.as_str(), jet.state, jet.location.as_str(), jet.hint_status), ("Jetpack", LeafState::Known, "Forsaken City", 30));
        // in my own world: known, with the place and its id
        let me = find(&b, &Holder::Me);
        assert_eq!((me.leaves[0].item.as_str(), me.leaves[0].location_id), ("Rend", Some(10)));
        // nobody knows
        let unknown: Vec<&str> = find(&b, &Holder::Unknown).leaves.iter().map(|l| l.item.as_str()).collect();
        assert_eq!(unknown, vec!["Dine", "Moon: Titan"]);
        assert!(find(&b, &Holder::Unknown).leaves.iter().all(|l| l.state == LeafState::Locked));
        // every item of the game appears exactly once
        let all: usize = b.iter().map(|x| x.leaves.len()).sum();
        assert_eq!(all, 6);
    }

    #[test]
    fn waits_lists_what_my_world_holds_for_others() {
        let b = waits(&state());
        assert_eq!(b.len(), 2);
        let mag = find(&b, &Holder::Player("Mag".into()));
        assert_eq!(mag.game, "Hollow Knight");
        // asked for with a priority hint first, sent off last
        assert_eq!((mag.leaves[0].item.as_str(), mag.leaves[0].state, mag.leaves[0].hint_status), ("Mantis Claw", LeafState::Known, 30));
        assert_eq!((mag.leaves[1].item.as_str(), mag.leaves[1].state), ("Geo", LeafState::Unlocked));
        assert_eq!((mag.unlocked(), mag.open()), (1, 1));
        let ana = find(&b, &Holder::Player("Ana".into()));
        assert_eq!((ana.leaves[0].state, ana.leaves[0].location_id), (LeafState::Locked, Some(13)));
        // the own items are not someone else's wait
        assert!(b.iter().all(|x| x.leaves.iter().all(|l| l.item != "Rend")));
    }

    #[test]
    fn empty_state_gives_an_empty_tree() {
        assert!(needs(&State::default()).is_empty());
        assert!(waits(&State::default()).is_empty());
    }

    #[test]
    fn hint_for_an_item_the_list_does_not_name_still_shows() {
        let mut st = state();
        st.item_names.retain(|n| n != "Jetpack");
        let b = needs(&st);
        assert_eq!(find(&b, &Holder::Player("Ana".into())).leaves[0].item, "Jetpack");
    }
