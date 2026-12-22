mod actions;
mod view;

use gitrooter_git::{CommitId, Stash};

use crate::relative_time::relative_time_short;
use crate::windows::repository::sidebar_menu::MenuItem;

pub use view::StashesView;

const NO_FILES: &[&str] = &[];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StashAction {
    Push,
    Apply,
    Pop,
    Drop,
    Branch,
}

impl StashAction {
    const ALL: [StashAction; 5] = [
        StashAction::Push,
        StashAction::Apply,
        StashAction::Pop,
        StashAction::Drop,
        StashAction::Branch,
    ];

    pub fn id(self) -> &'static str {
        match self {
            StashAction::Push => "stash.push",
            StashAction::Apply => "stash.apply",
            StashAction::Pop => "stash.pop",
            StashAction::Drop => "stash.drop",
            StashAction::Branch => "stash.branch",
        }
    }

    pub fn parse(id: &str) -> Option<StashAction> {
        StashAction::ALL
            .into_iter()
            .find(|action| action.id() == id)
    }
}

pub fn stash_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action(StashAction::Apply.id(), "Apply"),
        MenuItem::action(StashAction::Pop.id(), "Pop"),
        MenuItem::action(StashAction::Branch.id(), "Create branch from stash…"),
        MenuItem::Separator,
        MenuItem::danger(StashAction::Drop.id(), "Drop…"),
    ]
}

pub fn stashes_header_menu() -> Vec<MenuItem> {
    vec![MenuItem::action(StashAction::Push.id(), "Stash changes…")]
}

pub fn stash_name(index: usize) -> String {
    format!("stash@{{{index}}}")
}

pub fn stash_detail(stash: &Stash, now: i64) -> String {
    let age = relative_time_short(now, stash.time.seconds);
    match &stash.branch {
        Some(branch) => format!("{branch} · {age}"),
        None => age,
    }
}

pub fn stash_title(stash: &Stash) -> String {
    if stash.message.trim().is_empty() {
        stash_name(stash.index)
    } else {
        stash.message.clone()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashRef {
    pub index: usize,
    pub id: CommitId,
}

impl StashRef {
    pub fn of(stash: &Stash) -> StashRef {
        StashRef {
            index: stash.index,
            id: stash.id.clone(),
        }
    }

    fn name(&self) -> String {
        stash_name(self.index)
    }
}

pub fn follow(shown: &StashRef, stashes: &[Stash]) -> Option<StashRef> {
    stashes
        .iter()
        .find(|stash| stash.id == shown.id)
        .map(StashRef::of)
}

#[cfg(test)]
mod tests {
    use gitrooter_git::Timestamp;

    use super::*;

    fn id(digit: char) -> CommitId {
        digit.to_string().repeat(40).parse().unwrap()
    }

    fn stash(index: usize, digit: char, branch: Option<&str>, seconds: i64) -> Stash {
        Stash {
            index,
            message: format!("work {digit}"),
            id: id(digit),
            branch: branch.map(str::to_owned),
            time: Timestamp {
                seconds,
                offset_seconds: 0,
            },
        }
    }

    #[test]
    fn sidebar_details_show_branch_and_age() {
        let now = 1_000_000;
        assert_eq!(
            stash_detail(&stash(0, 'a', Some("main"), now - 3 * 3600), now),
            "main · 3h"
        );
        assert_eq!(stash_detail(&stash(0, 'a', None, now - 120), now), "2m");
    }

    #[test]
    fn empty_messages_fall_back_to_the_stash_name() {
        let mut unnamed = stash(4, 'a', None, 0);
        unnamed.message = " ".to_owned();
        assert_eq!(stash_title(&unnamed), "stash@{4}");
        assert_eq!(stash_title(&stash(1, 'b', None, 0)), "work b");
    }

    #[test]
    fn shown_stashes_are_followed_by_id_when_others_are_added() {
        let shown = StashRef {
            index: 0,
            id: id('a'),
        };
        let moved = [stash(0, 'b', None, 0), stash(1, 'a', None, 0)];
        assert_eq!(
            follow(&shown, &moved),
            Some(StashRef {
                index: 1,
                id: id('a'),
            })
        );
        assert_eq!(follow(&shown, &[stash(0, 'c', None, 0)]), None);
    }
}
