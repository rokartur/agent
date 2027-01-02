//! An agent announces its whole list of slash commands again and again, unchanged: the log takes one only when it is
//! not the list its replay already ends with.

use ade_core::event::{Event, Record};

/// The list a replay of a log ends with.
#[derive(Default)]
pub(super) struct CommandList(Option<Event>);

impl CommandList {
    pub(super) fn of(records: &[Record]) -> Self {
        let mut list = Self::default();
        for record in records {
            list.changes(&record.event);
        }
        list
    }

    /// Takes in `event`. False for a list that says what the last one said.
    pub(super) fn changes(&mut self, event: &Event) -> bool {
        match event {
            Event::Commands { .. } if self.0.as_ref() == Some(event) => return false,
            Event::Commands { .. } => self.0 = Some(event.clone()),
            Event::Replay => self.0 = None,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::{Command, retire};

    fn list(names: &[&str]) -> Event {
        Event::Commands { commands: names.iter().map(|name| Command { name: (*name).into(), ..Command::default() }).collect(), transcript: None }
    }

    fn records(events: Vec<Event>) -> Vec<Record> {
        events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 0, event }).collect()
    }

    #[test]
    fn a_list_of_commands_is_kept_only_when_a_replay_would_not_end_with_it() {
        let mut commands = CommandList::of(&[]);
        let kept: Vec<bool> = [list(&["review"]), list(&["review"]), Event::TurnStart, list(&["review"]), list(&["review", "plan"]), list(&["review"]), Event::Replay, list(&["review"])]
            .iter()
            .map(|event| commands.changes(event))
            .collect();
        assert_eq!(kept, [true, false, true, false, true, true, true, true]);
    }

    #[test]
    fn a_reopened_log_knows_its_list_unless_a_rewind_took_it_away() {
        let log = vec![list(&["review"]), Event::TurnStart, list(&["review", "plan"])];
        assert!(!CommandList::of(&records(log.clone())).changes(&list(&["review", "plan"])));
        let rewound = retire(records([log, vec![Event::Rewind { from: 1 }]].concat()));
        assert!(CommandList::of(&rewound).changes(&list(&["review", "plan"])));
        assert!(!CommandList::of(&rewound).changes(&list(&["review"])));
    }
}
