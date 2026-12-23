//! **Two processes never share a machine's port or devices** (docs/102 §7.1,
//! §7.6 "assign onto R"; bare metal and the batch scheduler, §9.3).
//!
//! The text targets start each engine process on one of the probed machines,
//! on the machine's own network. Placement used to count devices only, so a
//! prompt pool and an answer pool of one engine went onto one machine, both
//! listening on its port 8000, with nothing choosing which devices each
//! used, and the endpoints file named two pools at one address. Now every
//! process holds its engine's ports on its machine (two processes that
//! listen on one port go onto two machines, or the render is refused naming
//! the port), and bare metal selects the devices it placed each process on,
//! by the variable the device class names for it.
//!
//! Mutation, measured: the port test of `place()` taken out fails the first
//! two tests; the `select_devices` call taken out fails the third.

mod render_support;
mod serving_support;

use std::collections::BTreeMap;

use render_support::*;

/// Every text target of the catalogue: those that write an endpoints file.
fn text_targets(root: &std::path::Path) -> Vec<String> {
    targets(root)
        .into_iter()
        .filter(|t| {
            let r = render(root, "chat-a", &[t.as_str()]);
            r.said.iter().any(|s| s.objects.iter().any(|o| o["body"]["manifest"]["endpoints"].is_array()))
        })
        .collect()
}

#[test]
fn no_two_endpoints_share_an_address_and_port() {
    let root = overlay();
    let ts = text_targets(&root);
    assert!(ts.len() >= 2, "{ts:?}");
    let mut seen = 0;
    for t in &ts {
        for d in deployments(&root) {
            let r = render(&root, &d, &[t.as_str()]);
            for said in &r.said {
                for o in &said.objects {
                    let Some(list) = o["body"]["manifest"]["endpoints"].as_array() else { continue };
                    let mut at: BTreeMap<String, String> = BTreeMap::new();
                    for e in list {
                        seen += 1;
                        let key = format!("{}:{}", e["address"].as_str().unwrap_or_default(), e["port"].as_str().unwrap_or_default());
                        let name = e["name"].as_str().unwrap_or_default().to_string();
                        if let Some(first) = at.insert(key.clone(), name.clone()) {
                            panic!("{d} on {t}: '{first}' and '{name}' are both at {key}");
                        }
                    }
                }
            }
        }
    }
    assert!(seen > 10, "only {seen} endpoints were looked at");
}

#[test]
fn one_machine_for_two_pools_that_listen_on_one_port_is_refused_naming_it() {
    let one = "machine-01: {address: \"10.0.0.11\", class: gpu-80g, devices: 8}\n";
    let probed = std::fs::read_to_string(serving_support::repo().join("examples/serving/clusters/site-a/probed.yaml")).unwrap();
    let rest = &probed[probed.find("  machine-02").expect("machine-02 is probed")..];
    let root = overlay_edited(&[("clusters/site-a/probed.yaml", rest, "")]);
    assert!(std::fs::read_to_string(root.join("clusters/site-a/probed.yaml")).unwrap().contains(one.trim_end()));
    for t in text_targets(&overlay()) {
        let r = render(&root, "chat-b-pd", &[t.as_str()]);
        assert!(!r.ok(), "{t} put both pools of chat-b-pd on machine-01");
        assert!(
            r.refusals().any(|f| f.fact.contains("8000") && f.fact.contains("pool 'writers'")),
            "{t} does not say the port is why: {:?}",
            r.refusals().map(|f| &f.fact).collect::<Vec<_>>()
        );
    }
}

#[test]
fn bare_metal_selects_the_devices_it_placed_each_process_on() {
    let root = overlay();
    let t = target(&root, "bare-metal");
    for (d, devices) in [("chat-b-pd", "0,1"), ("chat-pp2", "0,1,2,3")] {
        let r = render(&root, d, &[t.as_str()]);
        assert!(r.ok(), "{}", r.stderr);
        let mut files = 0;
        for o in &r.target(&t).objects {
            if o["kind"] != "environment-file" {
                continue;
            }
            files += 1;
            let file = o["file"].as_str().unwrap();
            let text = o["body"]["text"]["text"].as_str().unwrap();
            assert!(
                text.lines().any(|l| l == format!("ACCELERATOR_VISIBLE_DEVICES={devices}")),
                "{d}: {file} does not select the {devices} devices it was placed on:\n{text}"
            );
        }
        assert!(files > 0, "{d} wrote no environment file");
    }
}

/// A count no machine list holds is refused once placement runs out, and the
/// render writes no more than one replica's files for it: it never spends
/// time in proportion to a count it has already refused.
#[test]
fn a_count_the_machines_cannot_hold_is_refused_without_writing_every_replica() {
    let root = overlay_edited(&[("deployments/chat-a/deployment.yaml", "together: {at-least: 1, at-most: 4,", "together: {at-least: 100000, at-most: 100000,")]);
    for t in text_targets(&overlay()) {
        let r = render(&root, "chat-a", &[t.as_str()]);
        assert!(!r.ok(), "{t} placed 100000 replicas on eight machines");
        assert!(r.refusals().any(|f| f.rule == "serving/a-unit-with-no-machine-to-run-on"), "{t}: {}", r.stderr);
        let objects: usize = r.said.iter().map(|s| s.objects.len()).sum();
        assert!(objects <= 4, "{t} wrote {objects} objects for a count it refused");
    }
}
