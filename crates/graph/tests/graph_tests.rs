use std::time::Instant;

use nocturne_graph::{
    CircleRing, GraphEdge, GraphNode, LayoutMode, RelationshipGraph, RelationshipKind, Viewport,
};

fn make_person(id: &str, label: &str, circle: CircleRing) -> GraphNode {
    GraphNode::new(id, label, circle)
}

#[test]
fn self_node_is_anchored_at_origin() {
    let mut graph = RelationshipGraph::new("you", "You");
    graph.add_node(make_person("a", "Maya", CircleRing::Inner).with_position(40.0, 20.0));
    graph.add_edge(GraphEdge::new("you", "a", RelationshipKind::BestFriend, 1.0));

    graph.settle(50);

    let you = graph.node("you").expect("self node must exist");
    assert_eq!(you.x, 0.0);
    assert_eq!(you.y, 0.0);
    assert_eq!(you.vx, 0.0);
    assert_eq!(you.vy, 0.0);
    assert!(you.is_self);
    assert!(you.pinned);
}

#[test]
fn self_node_cannot_be_dragged_away_from_origin() {
    let mut graph = RelationshipGraph::new("you", "You");
    let vp = Viewport::new(800.0, 600.0);
    graph.begin_drag("you").unwrap();
    graph.drag_to_screen("you", 120.0, 90.0, &vp).unwrap();
    graph.end_drag("you", true).unwrap();

    let you = graph.node("you").unwrap();
    assert_eq!((you.x, you.y), (0.0, 0.0));
}

#[test]
fn force_directed_step_and_settle_stabilizes_and_separates_nodes() {
    let mut graph = RelationshipGraph::new("you", "You");
    // Place two nodes almost on top of each other
    graph.add_node(make_person("a", "Alice", CircleRing::Inner).with_position(10.0, 0.0));
    graph.add_node(make_person("b", "Bob", CircleRing::Inner).with_position(10.5, 0.2));
    graph.add_edge(GraphEdge::new("you", "a", RelationshipKind::Family, 0.9));
    graph.add_edge(GraphEdge::new("you", "b", RelationshipKind::Friend, 0.7));

    let result = graph.settle(300);
    assert!(result.steps > 0);
    assert!(result.final_energy.is_finite());

    let a = graph.node("a").unwrap();
    let b = graph.node("b").unwrap();
    assert!(a.x.is_finite() && a.y.is_finite());
    assert!(b.x.is_finite() && b.y.is_finite());

    let dist = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
    assert!(
        dist > 20.0,
        "repulsion should separate overlapping nodes, got dist={dist}"
    );
}

#[test]
fn closer_edges_pull_nodes_closer_than_distant_circles() {
    let mut graph = RelationshipGraph::new("you", "You");
    graph.add_node(make_person("inner", "Inner", CircleRing::Inner).with_position(200.0, 0.0));
    graph.add_node(
        make_person("acq", "Acquaintance", CircleRing::Acquaintances).with_position(-200.0, 0.0),
    );
    graph.add_edge(GraphEdge::new("you", "inner", RelationshipKind::Partner, 1.0));
    graph.add_edge(GraphEdge::new(
        "you",
        "acq",
        RelationshipKind::Acquaintance,
        0.2,
    ));

    graph.settle(300);

    let inner = graph.node("inner").unwrap();
    let acq = graph.node("acq").unwrap();
    let d_inner = inner.x.hypot(inner.y);
    let d_acq = acq.x.hypot(acq.y);
    assert!(
        d_inner < d_acq,
        "inner node ({d_inner}) should settle closer to You than acquaintance ({d_acq})"
    );
}

#[test]
fn two_hundred_nodes_step_under_5ms_and_stay_bounded() {
    let mut graph = RelationshipGraph::new("you", "You");
    let rings = [
        CircleRing::Inner,
        CircleRing::Close,
        CircleRing::Friends,
        CircleRing::Acquaintances,
    ];
    for i in 0..199 {
        let ring = rings[i % rings.len()];
        let angle = (i as f32) * 0.618_034 * std::f32::consts::TAU;
        let r = 80.0 + (i as f32) * 2.0;
        let id = format!("p{i}");
        graph.add_node(
            make_person(&id, &format!("Person {i}"), ring)
                .with_position(r * angle.cos(), r * angle.sin())
                .with_arcana_badge("The Star"),
        );
        let weight = match ring {
            CircleRing::Inner => 0.95,
            CircleRing::Close => 0.75,
            CircleRing::Friends => 0.5,
            CircleRing::Acquaintances => 0.25,
            CircleRing::SelfCenter => 1.0,
        };
        graph.add_edge(GraphEdge::new("you", &id, RelationshipKind::Friend, weight));
        if i > 0 && i % 4 == 0 {
            graph.add_edge(GraphEdge::new(
                &id,
                format!("p{}", i - 1),
                RelationshipKind::Colleague,
                0.4,
            ));
        }
    }
    assert_eq!(graph.nodes().len(), 200);

    // Warmup one step
    graph.step(1.0 / 60.0);

    let frames = 20;
    let start = Instant::now();
    for _ in 0..frames {
        let energy = graph.step(1.0 / 60.0);
        assert!(energy.is_finite());
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / (frames as f64);
    assert!(
        avg_ms < 5.0,
        "expected 200-node step < 5ms per frame, got {avg_ms:.3}ms"
    );

    let limit = graph.config().bounds;
    for node in graph.nodes() {
        assert!(node.x.is_finite() && node.y.is_finite());
        assert!(node.x.abs() <= limit + 1e-3 && node.y.abs() <= limit + 1e-3);
    }
}

#[test]
fn orbit_view_places_circles_on_concentric_rings_with_even_angles() {
    let mut graph = RelationshipGraph::new("you", "You");
    for i in 0..4 {
        graph.add_node(make_person(&format!("in{i}"), "Inner", CircleRing::Inner));
    }
    for i in 0..3 {
        graph.add_node(make_person(&format!("cl{i}"), "Close", CircleRing::Close));
    }
    graph.add_node(make_person("fr0", "Friend", CircleRing::Friends));
    graph.add_node(make_person("ac0", "Acq", CircleRing::Acquaintances));

    graph.set_layout_mode(LayoutMode::Orbit);

    let you = graph.node("you").unwrap();
    assert_eq!((you.x, you.y), (0.0, 0.0));

    let r_inner: Vec<f32> = (0..4)
        .map(|i| {
            let n = graph.node(&format!("in{i}")).unwrap();
            n.x.hypot(n.y)
        })
        .collect();
    let r_close: Vec<f32> = (0..3)
        .map(|i| {
            let n = graph.node(&format!("cl{i}")).unwrap();
            n.x.hypot(n.y)
        })
        .collect();
    let r_friend = {
        let n = graph.node("fr0").unwrap();
        n.x.hypot(n.y)
    };
    let r_acq = {
        let n = graph.node("ac0").unwrap();
        n.x.hypot(n.y)
    };

    // All nodes in same ring have identical radius
    for r in &r_inner {
        assert!((r - r_inner[0]).abs() < 1e-3);
    }
    for r in &r_close {
        assert!((r - r_close[0]).abs() < 1e-3);
    }
    // Concentric ordering
    assert!(r_inner[0] > 0.0);
    assert!(r_inner[0] < r_close[0]);
    assert!(r_close[0] < r_friend);
    assert!(r_friend < r_acq);

    // Even angular distribution on the 4-node inner ring (90 degrees = PI/2 apart)
    let mut angles: Vec<f32> = (0..4)
        .map(|i| {
            let n = graph.node(&format!("in{i}")).unwrap();
            n.y.atan2(n.x).rem_euclid(std::f32::consts::TAU)
        })
        .collect();
    angles.sort_by(|a, b| a.total_cmp(b));
    let expected_step = std::f32::consts::FRAC_PI_2;
    for w in angles.windows(2) {
        assert!(((w[1] - w[0]) - expected_step).abs() < 1e-3);
    }
}

#[test]
fn viewport_hit_test_pan_pinch_zoom_and_drag_rearrange() {
    let mut graph = RelationshipGraph::new("you", "You");
    graph.add_node(
        make_person("maya", "Maya", CircleRing::Inner)
            .with_position(100.0, 0.0)
            .with_avatar("avatars/maya.png")
            .with_arcana_badge("The Moon"),
    );

    let mut vp = Viewport::new(800.0, 600.0);
    // World (0,0) maps to screen center (400, 300)
    assert_eq!(vp.world_to_screen(0.0, 0.0), (400.0, 300.0));
    assert_eq!(graph.hit_test(400.0, 300.0, &vp), Some("you"));
    assert_eq!(graph.hit_test(500.0, 300.0, &vp), Some("maya"));
    assert_eq!(graph.hit_test(10.0, 10.0, &vp), None);

    // Pinch zoom around screen (500, 300) keeps world point (100, 0) fixed under finger
    vp.pinch_zoom(2.0, 500.0, 300.0);
    let (sx, sy) = vp.world_to_screen(100.0, 0.0);
    assert!((sx - 500.0).abs() < 1e-3 && (sy - 300.0).abs() < 1e-3);
    assert_eq!(graph.hit_test(500.0, 300.0, &vp), Some("maya"));

    // Pan shifts screen coordinates
    vp.pan(40.0, -20.0);
    assert_eq!(graph.hit_test(540.0, 280.0, &vp), Some("maya"));

    // Drag to rearrange pins node during drag and updates world coords
    graph.begin_drag("maya").unwrap();
    assert!(graph.node("maya").unwrap().pinned);
    graph.drag_to_screen("maya", 640.0, 380.0, &vp).unwrap();
    let expected_world = vp.screen_to_world(640.0, 380.0);
    let maya = graph.node("maya").unwrap();
    assert!((maya.x - expected_world.0).abs() < 1e-3);
    assert!((maya.y - expected_world.1).abs() < 1e-3);
    graph.end_drag("maya", false).unwrap();
    assert!(!graph.node("maya").unwrap().pinned);
}
