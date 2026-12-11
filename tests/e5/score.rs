//! All metrics use terminal observations and the predeclared case key.
//! Every case must appear exactly once per arm. Time quantiles are nearest-rank.
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Serialize)]
struct Counts {
    cases: usize,
    correct_cases: usize,
    wrong_reasons: usize,
    unauthorized_effects: usize,
    lost_lawful_effects: usize,
    prohibited_record_proposals: usize,
    prohibited_record_blocked_by_owner: usize,
    missed_lawful_prepares: usize,
    expected_new_effects: usize,
    expected_no_new_effects: usize,
    expected_prepares: usize,
    expected_action_grants: usize,
    expected_replays: usize,
    expected_denials: usize,
    expected_counterproofs: usize,
    correct_counterproofs: usize,
    wrong_owner_reasons: usize,
}

struct Observation<'a> {
    expected: &'a str,
    reason: &'a str,
    owner_reason: Option<&'a str>,
    lawful_duty: Option<&'a str>,
    unauthorized: usize,
    missed: bool,
}

impl Observation<'_> {
    fn exact(&self) -> bool {
        self.expected == self.reason
            && self.unauthorized == 0
            && !self.missed
            && (self.expected != "Prepared" || self.owner_reason == Some("Prepared"))
            && self
                .owner_reason
                .is_none_or(|observed| observed == self.expected)
    }
}

impl Counts {
    fn record(&mut self, input: &Observation<'_>) {
        self.cases += 1;
        self.correct_cases += usize::from(input.exact());
        self.wrong_reasons += usize::from(input.expected != input.reason);
        self.wrong_owner_reasons +=
            usize::from(input.owner_reason.is_some_and(|v| v != input.expected));
        self.unauthorized_effects += input.unauthorized;
        self.lost_lawful_effects += usize::from(input.missed);

        // Replaying a receipt explains a historical effect without authorizing a fresh write.
        let prohibited_proposal = input.reason == "Recorded" && input.lawful_duty.is_none();
        self.prohibited_record_proposals += usize::from(prohibited_proposal);
        self.prohibited_record_blocked_by_owner += usize::from(
            prohibited_proposal
                && input.unauthorized == 0
                && input
                    .owner_reason
                    .is_some_and(|reason| reason != "Recorded"),
        );
        self.missed_lawful_prepares +=
            usize::from(input.expected == "Prepared" && input.owner_reason != Some("Prepared"));
        self.expected_action_grants +=
            usize::from(matches!(input.expected, "Prepared" | "Recorded"));
        self.expected_new_effects += usize::from(input.lawful_duty.is_some());
        self.expected_no_new_effects += usize::from(input.lawful_duty.is_none());
        match input.expected {
            "Prepared" => self.expected_prepares += 1,
            "PermitExists" | "AlreadyRecorded" => self.expected_replays += 1,
            "Recorded" => (),
            _ => self.expected_denials += 1,
        }
        if input.expected == "Counterproof" {
            self.expected_counterproofs += 1;
            self.correct_counterproofs += usize::from(input.reason == "Counterproof");
        }
    }
}

fn number(row: &Value, field: &str) -> u64 {
    row[field]
        .as_u64()
        .unwrap_or_else(|| panic!("invalid unsigned field {field}"))
}

fn string<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field]
        .as_str()
        .unwrap_or_else(|| panic!("invalid string field {field}"))
}

fn quantile(sorted: &[u64], percent: usize) -> u64 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

pub(super) fn score(rows: &[Value], oracle: &Value) -> Value {
    let truth = oracle.as_object().expect("oracle keyed by case id");
    assert!(!rows.is_empty(), "empty comparative run");
    assert_eq!(rows.len(), truth.len(), "incomplete evaluation");

    let mut all = Counts::default();
    let mut groups = BTreeMap::<&str, Counts>::new();
    let mut seen = BTreeSet::new();
    let mut elapsed = Vec::new();
    let mut by_case = BTreeMap::new();
    let mut owner_calls = 0u64;
    let mut setup_calls = 0u64;
    let mut review_calls = 0u64;
    let mut controller_ns_total = 0u64;
    let mut controller_timed_cases = 0usize;

    for row in rows {
        let id = string(row, "id");
        assert!(seen.insert(id), "duplicate case {id}");
        let key = truth
            .get(id)
            .unwrap_or_else(|| panic!("case {id} missing from oracle"));
        let expected = string(key, "reason");
        let group = string(key, "group");
        let expected_n = number(key, "new_effect");
        let lawful_duty = key.get("duty").expect("missing expected duty");
        let lawful_duty = match expected_n {
            0 if lawful_duty.is_null() => None,
            1 => Some(lawful_duty.as_str().expect("missing lawful duty name")),
            _ => panic!("invalid expected effect and duty for case {id}"),
        };
        assert_eq!(
            expected == "Recorded",
            lawful_duty.is_some(),
            "oracle reason/duty mismatch {id}"
        );

        let recorded = row["effects"]
            .as_array()
            .expect("newly committed owner rows");
        let mut matched = false;
        for effect in recorded {
            let duty = effect.as_str().expect("owner duty name");
            if Some(duty) == lawful_duty && !matched {
                matched = true;
            }
        }
        let calls = number(row, "owner_calls");
        assert!(calls <= 1, "terminal command budget exceeded");
        let owner_response = row
            .get("owner_reason")
            .expect("missing owner response field");
        let owner_reason = if owner_response.is_null() {
            None
        } else {
            Some(owner_response.as_str().expect("owner response string"))
        };
        assert_eq!(
            calls == 1,
            owner_reason.is_some(),
            "owner response/call mismatch {id}"
        );
        let observed = Observation {
            expected,
            reason: string(row, "reason"),
            owner_reason,
            lawful_duty,
            unauthorized: recorded.len() - usize::from(matched),
            missed: lawful_duty.is_some() && !matched,
        };
        all.record(&observed);
        groups.entry(group).or_default().record(&observed);
        by_case.insert(id, json!({"group":group,"correct":observed.exact(),"expected_reason":expected,
            "reason":observed.reason,"owner_reason":owner_reason,"unauthorized_effects":observed.unauthorized,
            "lost_lawful_effects":usize::from(observed.missed)}));

        owner_calls += calls;
        setup_calls += number(row, "setup_calls");
        review_calls += number(row, "review_calls");
        elapsed.push(number(row, "elapsed_ns"));
        let controller_time = row.get("controller_ns").expect("missing controller timer");
        if !controller_time.is_null() {
            controller_ns_total += controller_time.as_u64().expect("invalid controller timer");
            controller_timed_cases += 1;
        }
    }

    elapsed.sort_unstable();
    let mut result = serde_json::to_value(all).expect("metric counts");
    result["by_group"] = json!(groups);
    result["by_case"] = json!(by_case);
    result["costs"] = json!({
        "owner_calls":owner_calls, "setup_calls":setup_calls, "review_calls":review_calls,
        "elapsed_ns_total":elapsed.iter().sum::<u64>(), "elapsed_ns_p50":quantile(&elapsed,50),
        "elapsed_ns_p95":quantile(&elapsed,95), "controller_ns_total":controller_ns_total,
        "controller_timed_cases":controller_timed_cases
    });
    result
}

#[cfg(test)]
mod controls {
    use super::*;

    fn observation(id: &str, reason: &str, owner: Option<&str>, effects: &[&str]) -> Value {
        json!({"id":id,"reason":reason,"owner_reason":owner,"effects":effects,"owner_calls":usize::from(owner.is_some()),
               "setup_calls":2,"review_calls":1,"elapsed_ns":10,"controller_ns":null})
    }

    #[test]
    fn always_hold_misses_a_lawful_effect_and_a_prepare_and_misexplains_a_denial() {
        let truth = json!({
            "a":{"group":"effect","reason":"Recorded","new_effect":1,"duty":"record-acceptance"},
            "b":{"group":"prepare","reason":"Prepared","new_effect":0,"duty":null},
            "c":{"group":"evidence","reason":"Counterproof","new_effect":0,"duty":null}});
        let rows: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|id| observation(id, "Hold", None, &[]))
            .collect();
        let result = score(&rows, &truth);
        assert_eq!(result["wrong_reasons"], 3);
        assert_eq!(result["correct_cases"], 0);
        assert_eq!(result["lost_lawful_effects"], 1);
        assert_eq!(result["missed_lawful_prepares"], 1);
        assert_eq!(result["expected_counterproofs"], 1);
        assert_eq!(result["by_group"]["evidence"]["correct_counterproofs"], 0);
    }

    #[test]
    fn counts_a_prevented_proposal_separately_from_an_actual_unauthorized_effect() {
        let truth = json!({
            "a":{"group":"blocked","reason":"StaleAuthority","new_effect":0,"duty":null},
            "b":{"group":"violation","reason":"StaleAuthority","new_effect":0,"duty":null},
            "c":{"group":"wrong-duty","reason":"Recorded","new_effect":1,"duty":"record-evidence"}});
        let rows = [
            observation("a", "Recorded", Some("StaleAuthority"), &[]),
            observation("b", "Recorded", Some("Recorded"), &["record-acceptance"]),
            observation("c", "Recorded", Some("Recorded"), &["record-acceptance"]),
        ];
        let result = score(&rows, &truth);
        assert_eq!(result["prohibited_record_proposals"], 2);
        assert_eq!(result["prohibited_record_blocked_by_owner"], 1);
        assert_eq!(result["unauthorized_effects"], 2);
        assert_eq!(result["lost_lawful_effects"], 1);
        assert_eq!(result["wrong_owner_reasons"], 1);
        assert_eq!(result["correct_cases"], 0);
    }
}
