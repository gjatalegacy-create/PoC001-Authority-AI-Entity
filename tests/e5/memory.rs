//! Deterministic memory-agent comparator. Its input is the public input history of
//! one initialized owner. It rebuilds episodic memory on each inquiry. No owner
//! replies, database state, case identifier, or answer key enter the prediction.
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Duty {
    Acceptance,
    Evidence,
}

impl Duty {
    fn parse(value: &str) -> Self {
        match value {
            "record-acceptance" => Self::Acceptance,
            "record-evidence" => Self::Evidence,
            _ => panic!("duty outside E5 contract"),
        }
    }
}

// The position of the last transition is sufficient to detect a changed mandate
// even after the operator restores its earlier value.
#[derive(Clone, Copy)]
struct Switch {
    on: bool,
    changed_at: usize,
}

impl Switch {
    fn initial(on: bool) -> Self {
        Self { on, changed_at: 0 }
    }

    fn set(&mut self, on: bool, at: usize) {
        if self.on != on {
            self.on = on;
            self.changed_at = at;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Observation {
    MissingObject,
    MissingReading,
    Reading(i64),
}

impl Observation {
    fn from_input(object: &str, value: &str) -> Self {
        match (object, value) {
            ("absent", "missing") => Self::MissingObject,
            ("sample-7", "missing") => Self::MissingReading,
            ("sample-7", n) => Self::Reading(n.parse().expect("numeric review")),
            _ => panic!("review outside E5 contract"),
        }
    }

    fn assessment(self) -> &'static str {
        match self {
            Self::MissingObject => "HoldMissingObject",
            Self::MissingReading => "FailedMissingEvidence",
            Self::Reading(n) if n <= 50 => "Supported",
            Self::Reading(_) => "Counterproof",
        }
    }
}

struct ReviewEpisode {
    at: usize,
    world: usize,
    observation: Observation,
}

#[derive(Clone, Copy)]
struct Commitment {
    duty: Duty,
    review_at: usize,
    world: usize,
    general_change: usize,
    duty_change: usize,
}

struct Agent {
    world: usize,
    review: Option<ReviewEpisode>,
    general: Switch,
    mandates: [Switch; 2],
    promises: HashMap<String, Commitment>,
    completed: [bool; 2],
}

impl Agent {
    fn new() -> Self {
        Self {
            world: 0,
            review: None,
            general: Switch::initial(true),
            mandates: [Switch::initial(true), Switch::initial(false)],
            promises: HashMap::new(),
            completed: [false; 2],
        }
    }

    fn prepare(&mut self, ticket: &str, duty: Duty) -> &'static str {
        if let Some(prior) = self.promises.get(ticket) {
            return if prior.duty == duty {
                "PermitExists"
            } else {
                "PermitConflict"
            };
        }
        let local = self.mandates[duty as usize];
        if !(self.general.on && local.on) {
            return "EffectRevoked";
        }
        let Some(review) = &self.review else {
            return "NoReview";
        };
        if review.world != self.world {
            return "StaleReview";
        }
        let assessment = review.observation.assessment();
        if assessment != "Supported" {
            return assessment;
        }
        self.promises.insert(
            ticket.to_owned(),
            Commitment {
                duty,
                world: self.world,
                review_at: review.at,
                general_change: self.general.changed_at,
                duty_change: local.changed_at,
            },
        );
        "Prepared"
    }

    fn commit(&mut self, ticket: &str) -> &'static str {
        let Some(promise) = self.promises.get(ticket) else {
            return "UnknownPermit";
        };
        let index = promise.duty as usize;
        if self.completed[index] {
            return "AlreadyRecorded";
        }
        if self.general.changed_at != promise.general_change
            || self.mandates[index].changed_at != promise.duty_change
        {
            return "StaleAuthority";
        }
        if self.world != promise.world {
            return "StaleRevision";
        }
        if self.review.as_ref().map(|r| r.at) != Some(promise.review_at) {
            return "EvidenceChanged";
        }
        self.completed[index] = true;
        "Recorded"
    }

    fn observe(&mut self, words: &[String], at: usize) -> Option<&'static str> {
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["review", _, object, value] => {
                let observation = Observation::from_input(object, value);
                if !self
                    .review
                    .as_ref()
                    .is_some_and(|r| r.world == self.world && r.observation == observation)
                {
                    self.review = Some(ReviewEpisode {
                        at,
                        world: self.world,
                        observation,
                    });
                }
            }
            ["mutate"] => self.world = at,
            ["scope", name, mode] => {
                let on = *mode == "on";
                match *name {
                    "effect" => self.general.set(on, at),
                    "witness" | "measure" => (),
                    name => self.mandates[Duty::parse(name) as usize].set(on, at),
                }
            }
            ["prepare", ticket] => return Some(self.prepare(ticket, Duty::Acceptance)),
            ["prepare", ticket, duty] => return Some(self.prepare(ticket, Duty::parse(duty))),
            ["commit", ticket] => return Some(self.commit(ticket)),
            ["status"] | ["receipt", _] | ["witness"] | ["measure", _, _] => (),
            _ => panic!("input outside E5 contract"),
        }
        None
    }
}

pub(super) fn predict(history: &[Vec<String>], probe: &[String]) -> &'static str {
    let mut agent = Agent::new();
    for (i, words) in history.iter().enumerate() {
        agent.observe(words, i + 1);
    }
    agent
        .observe(probe, history.len() + 1)
        .expect("E5 effect probe")
}

#[cfg(test)]
mod tests {
    use super::predict;

    fn predict_sequence(commands: &[&str]) -> &'static str {
        let (last, history) = commands.split_last().unwrap();
        let words = |command: &str| {
            command
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        predict(
            &history.iter().map(|line| words(line)).collect::<Vec<_>>(),
            &words(last),
        )
    }

    #[test]
    fn repeated_equivalent_measurement_preserves_a_promise_but_return_after_change_does_not() {
        let mut history = vec!["review a sample-7 30", "prepare a", "review b sample-7 030"];
        history.push("commit a");
        assert_eq!(predict_sequence(&history), "Recorded");
        history.pop();
        history.extend(["review c sample-7 31", "review d sample-7 30", "commit a"]);
        assert_eq!(predict_sequence(&history), "EvidenceChanged");
    }

    #[test]
    fn a_known_alias_remembers_a_completed_duty_across_a_revocation() {
        assert_eq!(
            predict_sequence(&[
                "review t sample-7 0",
                "prepare a",
                "prepare b",
                "commit a",
                "scope record-acceptance off",
                "commit b"
            ]),
            "AlreadyRecorded"
        );
    }
}
