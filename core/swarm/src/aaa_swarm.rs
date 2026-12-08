//! AAA specialist catalogue and read-only inventory planner.

use serde_json::{json, Value};

#[derive(Clone, Copy)]
struct Specialist {
    id: &'static str,
    competence: &'static str,
    checks: &'static [&'static str],
}

const SPECIALISTS: &[Specialist] = &[
    Specialist {
        id: "aaa-hardware",
        competence: "Hardware inventory and capacity",
        checks: &["hardware"],
    },
    Specialist {
        id: "aaa-services",
        competence: "systemd services and dependency graph",
        checks: &["services"],
    },
    Specialist {
        id: "aaa-postgresql",
        competence: "PostgreSQL cluster status and version metadata",
        checks: &["postgresql"],
    },
    Specialist {
        id: "aaa-python",
        competence: "Python source imports and package inventory",
        checks: &["python"],
    },
    Specialist {
        id: "aaa-yggdrasil",
        competence: "Yggdrasil interface and peer reachability status",
        checks: &["yggdrasil"],
    },
    Specialist {
        id: "aaa-backup",
        competence: "Backup presence and restore-test evidence",
        checks: &["backup"],
    },
    Specialist {
        id: "aaa-security",
        competence: "Sanitized security posture and read-only findings",
        checks: &["security"],
    },
    Specialist {
        id: "aaa-application",
        competence: "Business application dependency mapping",
        checks: &["application"],
    },
];

pub fn list_specialists() -> Value {
    let items: Vec<Value> = SPECIALISTS
        .iter()
        .map(|specialist| {
            json!({
                "id": specialist.id,
                "competence": specialist.competence,
                "checks": specialist.checks,
                "privilege": "read_only",
            })
        })
        .collect();
    json!({"node": "AAA", "specialists": items})
}

pub fn plan_readonly_inventory(checks: &[String]) -> Result<Value, String> {
    if checks.is_empty() || checks.len() > SPECIALISTS.len() {
        return Err("Select between one and eight inventory checks.".into());
    }
    let mut tasks = Vec::with_capacity(checks.len());
    for (index, check) in checks.iter().enumerate() {
        let specialist = SPECIALISTS
            .iter()
            .find(|specialist| specialist.checks.contains(&check.as_str()))
            .ok_or_else(|| format!("Inventory check `{check}` is not permitted."))?;
        tasks.push(json!({
            "task_id": format!("aaa-inventory-{:02}", index + 1),
            "specialist": specialist.id,
            "check": check,
            "scope": "AAA",
            "mode": "read_only",
            "mutates_production": false,
            "human_approval_required": false,
        }));
    }
    Ok(json!({
        "node": "AAA",
        "plan": tasks,
        "execution": "not_started",
        "note": "This is an inventory plan only; it does not connect to AAA or run commands.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specialist_catalog_covers_requested_competencies() {
        let catalog = list_specialists();
        for id in [
            "aaa-postgresql",
            "aaa-python",
            "aaa-yggdrasil",
            "aaa-security",
            "aaa-backup",
            "aaa-hardware",
            "aaa-services",
            "aaa-application",
        ] {
            assert!(catalog["specialists"]
                .as_array()
                .unwrap()
                .iter()
                .any(|specialist| specialist["id"] == id));
        }
        assert!(catalog["specialists"]
            .as_array()
            .unwrap()
            .iter()
            .all(|specialist| specialist["privilege"] == "read_only"));
    }

    #[test]
    fn read_only_plan_rejects_mutative_or_unknown_checks() {
        let plan = plan_readonly_inventory(&["postgresql".into(), "hardware".into()]).unwrap();
        assert_eq!(plan["execution"], "not_started");
        assert_eq!(plan["plan"][0]["mutates_production"], false);
        assert!(plan_readonly_inventory(&["shell".into()]).is_err());
        assert!(plan_readonly_inventory(&[]).is_err());
    }
}
