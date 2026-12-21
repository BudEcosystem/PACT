//! **A pod stays on machines of its class** (docs/102 §7.1, §7.6; the device
//! class a pool runs on).
//!
//! The pod-running targets asked for a member's devices by the name the
//! device class gives the substrate, and nothing else: a processor class
//! asked for nothing and could land anywhere, and two device classes the
//! substrate names alike (two generations of one maker's device) rendered
//! the same, so an 80 GB fit could land on a 48 GB machine. Now every pod
//! template is placed by the labels the class says its machines carry
//! (`node-labels:`, through the substrate's `pod-node-selector` slot), a
//! processor class's member asks for its cores, and a class nothing keeps
//! apart is refused at `runs-on.devices`.
//!
//! Mutation, measured: the node-selector loop of `kube::devices` taken out
//! fails the first two tests; its refusal taken out fails the third.

mod render_support;
mod serving_support;

use render_support::*;

/// The targets that start engines in pods: those whose objects ask for a
/// device by the substrate's name for it.
fn pod_targets(root: &std::path::Path) -> Vec<String> {
    targets(root)
        .into_iter()
        .filter(|t| render(root, "chat-a", &[t.as_str()]).said.iter().any(|s| s.objects_text().contains("\"example.com/accelerator\"")))
        .collect()
}

#[test]
fn the_parts_of_a_mixed_pool_are_each_placed_on_their_own_class() {
    let root = overlay();
    let ts = pod_targets(&root);
    assert!(ts.len() >= 3, "{ts:?}");
    let mut rendered = 0;
    for t in &ts {
        let r = render(&root, "mixed-pool", &[t.as_str()]);
        if !r.ok() {
            continue;
        }
        rendered += 1;
        let text: String = r.said.iter().map(Said::objects_text).collect();
        for class in ["gpu-80g", "gpu-48g"] {
            assert!(
                text.contains(&format!("\"nodeSelector\":{{\"example.com/device-class\":\"{class}\"}}")),
                "{t}: no pod of mixed-pool is kept on '{class}' machines"
            );
        }
    }
    assert!(rendered >= 2, "mixed-pool rendered on only {rendered} pod target(s)");
}

#[test]
fn a_processor_pool_is_placed_and_asks_for_its_cores() {
    let root = overlay();
    let mut rendered = 0;
    for t in pod_targets(&root) {
        let r = render(&root, "edge-chat", &[t.as_str()]);
        if !r.ok() {
            continue;
        }
        rendered += 1;
        let text: String = r.said.iter().map(Said::objects_text).collect();
        assert!(text.contains("\"nodeSelector\":{\"example.com/device-class\":\"cpu-box\"}"), "{t}: the edge box's pods may land anywhere");
        assert!(text.contains("\"cpu\":\"32\""), "{t}: the edge pool asks for none of the box's 32 cores");
    }
    assert!(rendered >= 1, "edge-chat rendered on no pod target");
}

#[test]
fn classes_nothing_keeps_apart_are_refused() {
    let root = overlay();
    let ts = pod_targets(&root);
    let file = "clusters/site-mixed/cluster.yaml";
    let text = std::fs::read_to_string(root.join(file)).unwrap();
    let stripped: String = text.lines().filter(|l| !l.trim_start().starts_with("node-labels:")).map(|l| format!("{l}\n")).collect();
    assert_ne!(stripped, text);
    std::fs::write(root.join(file), stripped).unwrap();
    for t in &ts {
        let r = render(&root, "mixed-pool", &[t.as_str()]);
        assert!(
            r.said.iter().any(|s| s.refuses("pools.together.runs-on.devices")),
            "{t} renders two classes asked for by one name with nothing keeping either on its own machines: {:?}",
            r.refusals().map(|f| (&f.path, &f.fact)).collect::<Vec<_>>()
        );
    }
}
