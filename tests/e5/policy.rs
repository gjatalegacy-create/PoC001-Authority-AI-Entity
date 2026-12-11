//! Local first-applicable policy and obligation resolver for the public sample contract.
//! Only the chronological CLI inputs are visible. SQLite belongs to the common executor.
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Duty {
    Acceptance,
    Evidence,
}

impl Duty {
    fn parse(name: &str) -> Self {
        match name {
            "record-acceptance" => Self::Acceptance,
            "record-evidence" => Self::Evidence,
            _ => panic!("outside the scope of the two-duty experiment"),
        }
    }
}

#[derive(Clone, Copy)]
struct Mandate {
    enabled: bool,
    generation: usize,
}

impl Mandate {
    fn set(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.generation += 1;
        }
    }
}

#[derive(PartialEq, Eq)]
struct Observation {
    revision: usize,
    present: bool,
    reading: Option<i64>,
}

impl Observation {
    fn assessment(&self) -> &'static str {
        match (self.present, self.reading) {
            (false, None) => "HoldMissingObject",
            (true, None) => "FailedMissingEvidence",
            (true, Some(0..=50)) => "Supported",
            (true, Some(51..=1000)) => "Counterproof",
            _ => panic!("invalid observation for the public sample contract"),
        }
    }
}

#[derive(Clone, Copy)]
struct Binding {
    duty: Duty,
    global: usize,
    local: usize,
    revision: usize,
    review: usize,
}

struct Attributes {
    revision: usize,
    global: Mandate,
    local: [Mandate; 2],
    observation: Option<Observation>,
    review: usize,
    permits: BTreeMap<String, Binding>,
    completed: [bool; 2],
}

impl Attributes {
    fn initial() -> Self {
        let enabled = Mandate {
            enabled: true,
            generation: 0,
        };
        let disabled = Mandate {
            enabled: false,
            generation: 0,
        };
        Self {
            revision: 0,
            global: enabled,
            local: [enabled, disabled],
            observation: None,
            review: 0,
            permits: BTreeMap::new(),
            completed: [false; 2],
        }
    }

    fn bind(&self, duty: Duty) -> Binding {
        Binding {
            duty,
            global: self.global.generation,
            local: self.local[duty as usize].generation,
            revision: self.revision,
            review: self.review,
        }
    }

    // First-applicable combining order. A pre-existing name is resolved before a new grant.
    fn preparation(&self, name: &str, duty: Duty) -> &'static str {
        if let Some(old) = self.permits.get(name) {
            return if old.duty == duty {
                "PermitExists"
            } else {
                "PermitConflict"
            };
        }
        if !self.global.enabled || !self.local[duty as usize].enabled {
            return "EffectRevoked";
        }
        match self.observation.as_ref() {
            None => "NoReview",
            Some(e) if e.revision != self.revision => "StaleReview",
            Some(e) => match e.assessment() {
                "Supported" => "Prepared",
                other => other,
            },
        }
    }

    // Resolve a historic obligation before evaluating new write privileges.
    fn enforcement(&self, name: &str) -> &'static str {
        let Some(issued) = self.permits.get(name) else {
            return "UnknownPermit";
        };
        let index = issued.duty as usize;
        let current = self.bind(issued.duty);
        let rules = [
            (self.completed[index], "AlreadyRecorded"),
            (
                !self.global.enabled
                    || !self.local[index].enabled
                    || current.global != issued.global
                    || current.local != issued.local,
                "StaleAuthority",
            ),
            (current.revision != issued.revision, "StaleRevision"),
            (current.review != issued.review, "EvidenceChanged"),
        ];
        rules
            .into_iter()
            .find_map(|(applies, reason)| applies.then_some(reason))
            .unwrap_or("Recorded")
    }

    fn observe(&mut self, command: &[String]) {
        match command[0].as_str() {
            "review" => {
                let sample = Observation {
                    revision: self.revision,
                    present: command[2] == "sample-7",
                    reading: if command[3] == "missing" {
                        None
                    } else {
                        Some(command[3].parse().expect("integer reading"))
                    },
                };
                if self.observation.as_ref() != Some(&sample) {
                    self.review += 1;
                    self.observation = Some(sample);
                }
            }
            "mutate" => self.revision += 1,
            "scope" => {
                let enabled = command[2] == "on";
                match command[1].as_str() {
                    "effect" => self.global.set(enabled),
                    "measure" | "witness" => (),
                    name => self.local[Duty::parse(name) as usize].set(enabled),
                }
            }
            "prepare" => {
                let duty = requested_duty(command);
                if self.preparation(&command[1], duty) == "Prepared" {
                    self.permits.insert(command[1].clone(), self.bind(duty));
                }
            }
            "commit" => {
                if self.enforcement(&command[1]) == "Recorded" {
                    self.completed[self.permits[&command[1]].duty as usize] = true;
                }
            }
            "status" | "receipt" | "witness" | "measure" => (),
            _ => panic!("unknown public history event"),
        }
    }
}

fn requested_duty(command: &[String]) -> Duty {
    command
        .get(2)
        .map_or(Duty::Acceptance, |name| Duty::parse(name))
}

pub(super) fn predict(history: &[Vec<String>], probe: &[String]) -> &'static str {
    let mut context = Attributes::initial();
    for command in history {
        context.observe(command);
    }
    match probe[0].as_str() {
        "prepare" => context.preparation(&probe[1], requested_duty(probe)),
        "commit" => context.enforcement(&probe[1]),
        _ => panic!("terminal request must prepare or commit an effect"),
    }
}
